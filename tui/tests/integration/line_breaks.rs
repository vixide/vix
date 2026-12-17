//! Lines end where language servers, Git and Tree-sitter end them (T1036):
//! a form feed, VT, NEL, U+2028 and U+2029 are text, so go to line, the Git
//! gutter, blame and workspace search all name the line the user sees. A
//! lone CR ends a line for Vix (and a language server) but not for Git or
//! ripgrep: the tests below pin that mismatch down instead of hiding it.

use crate::integration::common::{app_at, key, keycode, unique_dir};
#[cfg(feature = "git")]
use crate::integration::common::{commit_all, fixture_git, init_git_repo};
use std::fs;
use vix::app::App;
use vix_input::KeyCode;

/// The characters that are text to Vix since T1036.
const TEXT_BREAKS: [char; 5] = ['\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'];

fn cursor(app: &App) -> usize {
    app.editor.active_tab().unwrap().editor.get_cursor()
}

/// Go to line 2 from the palette (`:2`) lands on the line after a text
/// break, and `:3` on the line after a lone CR's.
#[test]
fn go_to_line_counts_lines_as_the_server_does() {
    for (i, ch) in TEXT_BREAKS.iter().enumerate() {
        let dir = unique_dir(&format!("t1036-goto-{i}"));
        let file = dir.join("f.txt");
        fs::write(&file, format!("a{ch}b\nccc\n")).unwrap();
        let mut app = app_at(&dir);
        app.open_initial(&file);
        app.run_action("tools.palette");
        for c in ":2".chars() {
            app.on_key(key(c));
        }
        app.on_key(keycode(KeyCode::Enter));
        assert_eq!(app.editor.cursor_1based(), (2, 1), "{ch:?}");
        assert_eq!(cursor(&app), 4, "{ch:?}: the first c");
        fs::remove_dir_all(&dir).ok();
    }
    let dir = unique_dir("t1036-goto-cr");
    let file = dir.join("f.txt");
    fs::write(&file, "a\rb\nc\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.editor
        .goto(3, None, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(cursor(&app), 4, "a lone CR ends line 1: line 3 is c");
    fs::remove_dir_all(&dir).ok();
}

/// A workspace search hit after a text break opens on its line.
#[test]
fn workspace_search_hits_open_on_their_line() {
    for (i, ch) in TEXT_BREAKS.iter().enumerate() {
        let dir = unique_dir(&format!("t1036-search-{i}"));
        fs::write(dir.join("a.txt"), format!("a{ch}b\nneedle\n")).unwrap();
        let mut app = app_at(&dir);
        app.run_action("search.workspace");
        for c in "needle".chars() {
            app.on_key(key(c));
        }
        app.wait_for_workspace_search();
        let hit = app
            .workspace_search
            .as_ref()
            .unwrap()
            .selected_hit()
            .unwrap();
        assert_eq!(hit.line, 2, "{ch:?}");
        app.on_key(keycode(KeyCode::Enter));
        assert_eq!(app.editor.cursor_1based(), (2, 1), "{ch:?}");
        fs::remove_dir_all(&dir).ok();
    }
}

/// The mismatch: ripgrep counts lines at `\n` only, so after a lone CR its
/// line 2 is Vix's line 3, and the hit opens one line early.
#[test]
fn a_lone_cr_puts_a_search_hit_one_line_early() {
    let dir = unique_dir("t1036-search-cr");
    fs::write(dir.join("a.txt"), "a\rb\nneedle\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    let hit = app
        .workspace_search
        .as_ref()
        .unwrap()
        .selected_hit()
        .unwrap();
    assert_eq!(hit.line, 2, "ripgrep's line");
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(
        app.editor.cursor_1based().0,
        2,
        "Vix's line 2 is b, not needle"
    );
    fs::remove_dir_all(&dir).ok();
}

/// A hunk's lines and its head text are cut where the editor cuts lines
/// (LF, CRLF, lone CR: `similar`'s line diff agrees), and a form feed or
/// U+2028 is text in its line.
#[test]
fn git_hunks_and_marks_count_lines_as_the_editor_does() {
    use vix_git::{LineMark, diff_marks, hunks};
    let h = hunks("a\rb\nc\n", "a\rB\nc\n");
    assert_eq!((h[0].current_start, h[0].current_end), (1, 2));
    assert_eq!(h[0].head_text, "b\n");
    for ch in TEXT_BREAKS {
        let marks = diff_marks(&format!("a{ch}b\nc\n"), &format!("a{ch}b\nC\n"));
        assert_eq!(marks, [(1, LineMark::Modified)], "{ch:?}");
    }
    let marks = diff_marks("a\rb\rc\rd\r", "a\rb\r");
    assert_eq!(
        marks,
        [(1, LineMark::Deleted)],
        "a delete past the end clamps to the last line"
    );
}

/// A committed file with `text` as `a.txt`, open in an app.
#[cfg(feature = "git")]
fn committed(tag: &str, text: &str) -> (std::path::PathBuf, App) {
    let dir = dunce::canonicalize(unique_dir(tag)).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), text).unwrap();
    commit_all(&dir, "first");
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&dir.join("a.txt"));
    (dir, app)
}

/// The Git gutter marks the line that changed, after a text break and after
/// a lone CR alike: its diff cuts lines where the buffer does.
#[cfg(feature = "git")]
#[test]
fn the_git_gutter_marks_the_changed_line() {
    let mut cases: Vec<(String, usize)> = TEXT_BREAKS
        .iter()
        .map(|ch| (format!("a{ch}b\nc\n"), 2))
        .collect();
    cases.push(("a\rb\nc\n".to_string(), 3));
    for (i, (text, line)) in cases.iter().enumerate() {
        let (dir, mut app) = committed(&format!("t1036-gutter-{i}"), text);
        app.editor
            .goto(*line, None, ratatui::layout::Rect::new(0, 0, 80, 24));
        app.on_key(key('x'));
        app.refresh_git_gutter();
        let marks = app
            .editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .cloned();
        let lines: Vec<usize> = marks.unwrap_or_default().iter().map(|m| m.0).collect();
        assert_eq!(lines, [line - 1], "{text:?}");
        fs::remove_dir_all(&dir).ok();
    }
}

/// Blame on line 2 of `a<FF>b\nc\n` names the commit that added `c`.
/// After a lone CR (`a\rb\nc\n`) Vix's line 2 is `b`, from the first
/// commit, but Git's line 2 is `c`: blame names the second commit, the
/// documented mismatch.
#[cfg(feature = "git")]
#[test]
fn blame_follows_the_line_except_after_a_lone_cr() {
    for (i, first) in ["a\u{0C}b\n", "a\rb\n"].iter().enumerate() {
        let dir = dunce::canonicalize(unique_dir(&format!("t1036-blame-{i}"))).unwrap();
        init_git_repo(&dir, "Test");
        fs::write(dir.join("a.txt"), first).unwrap();
        commit_all(&dir, "first");
        fs::write(dir.join("a.txt"), format!("{first}c\n")).unwrap();
        fixture_git(&dir, &["commit", "-q", "-am", "second"]);
        let mut app = app_at(&dir);
        app.refresh_git();
        app.open_initial(&dir.join("a.txt"));
        app.editor
            .goto(2, None, ratatui::layout::Rect::new(0, 0, 80, 24));
        app.run_action("git.blame");
        assert!(app.status.contains("second"), "{first:?}: {}", app.status);
        fs::remove_dir_all(&dir).ok();
    }
}
