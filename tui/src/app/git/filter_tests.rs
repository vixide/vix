//! T1082: the gutter, the hunk actions, the diffs and the merge editor on
//! files whose stored form is not their text: a `filter=` attribute, line-end
//! conversion, another encoding. Real git, real filters (shell commands).
#![cfg(unix)] // the filters are shell commands
#![allow(clippy::unwrap_used, reason = "tests fail loudly on a broken fixture")]

use super::tests::{app_with, git, goto_line, repo, set_text};
use super::*;

/// ROT13: both sides of the filter are one command, so text that was cleaned
/// twice, or never smudged, shows.
const ROT13: &str = "tr a-zA-Z n-za-mN-ZA-M";
const FIVE: &str = "one\ntwo\nthree\nfour\nfive\n";
const EDITED: &str = "one\nTWO\nthree\nfour\nFIVE\n";

/// An app on `a.txt`, committed as `body` under `attributes` with the `rot`
/// filter configured.
fn filtered(tag: &str, attributes: &str, body: &[u8]) -> (PathBuf, App) {
    let (d, mut app) = app_with(tag, &[("seed.txt", "seed\n")]);
    git(&d, &["config", "filter.rot.clean", ROT13]);
    git(&d, &["config", "filter.rot.smudge", ROT13]);
    std::fs::write(d.join(".gitattributes"), attributes).unwrap();
    std::fs::write(d.join("a.txt"), body).unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "filtered"]);
    app.open_path(&d.join("a.txt"), false);
    app.refresh_git();
    (d, app)
}

fn trust(app: &mut App) {
    let mut session = app.load_session();
    session.set_scripts_trusted(&app.session_key(), Some(true));
    app.store_session_or_warn(&session);
}

fn marked_lines(app: &mut App) -> Vec<usize> {
    app.refresh_git_gutter();
    let marks = app.editor.active_tab().unwrap().editor.gutter_marks();
    let mut lines: Vec<usize> = marks.into_iter().flatten().map(|mark| mark.0).collect();
    lines.sort_unstable();
    lines
}

/// The index as `git checkout` would write it.
fn staged(d: &Path) -> String {
    git(d, &["cat-file", "--filters", ":a.txt"])
}

/// The reproduction: the untouched file has no marks, and staging one hunk
/// leaves the other lines as they were. It used to mark every line and store
/// the others filtered twice, reporting success.
#[test]
fn a_filtered_file_stages_and_unstages_one_hunk() {
    let (d, mut app) = filtered("filter-hunk", "*.txt filter=rot\n", FIVE.as_bytes());
    trust(&mut app);
    assert_eq!(marked_lines(&mut app), Vec::<usize>::new());

    set_text(&mut app, EDITED);
    assert_eq!(marked_lines(&mut app), [1, 4]);
    goto_line(&mut app, 1);
    app.run_git_action("git.stage_hunk");
    assert_eq!(app.status, t!("status.hunk_staged").to_string());
    assert_eq!(staged(&d).trim_end(), "one\nTWO\nthree\nfour\nfive");
    app.set_gutter_base("index");
    assert_eq!(marked_lines(&mut app), [4], "the index base too");

    app.run_git_action("git.unstage_hunk");
    assert_eq!(app.status, t!("status.hunk_unstaged").to_string());
    assert_eq!(staged(&d).trim_end(), FIVE.trim_end());

    app.run_git_action("git.revert_hunk");
    assert_eq!(super::tests::text(&app), "one\ntwo\nthree\nfour\nFIVE\n");
    app.git_diff_active(DiffBase::Head);
    let view = app.diff_view.take().expect("a diff");
    assert!(view.lines.iter().any(|l| l.text.contains("five")));
    let _ = std::fs::remove_dir_all(d);
}

/// Before trust: no marks, no hunk action, no diff, and no filter command;
/// the user is asked, and a yes makes it all work at once.
#[test]
fn an_untrusted_filter_is_asked_about_not_run() {
    let (d, mut app) = filtered("filter-ask", "*.txt filter=rot\n", FIVE.as_bytes());
    let before = git(&d, &["ls-files", "-s", "a.txt"]);
    set_text(&mut app, EDITED);
    goto_line(&mut app, 1);
    assert_eq!(marked_lines(&mut app), Vec::<usize>::new());
    assert!(app.script_trust.is_none(), "looking at a file asks nothing");

    let refused = t!("status.git_filter_untrusted", filter = "rot").to_string();
    for action in [
        "git.stage_hunk",
        "git.unstage_hunk",
        "git.revert_hunk",
        "git.diff_head",
        "git.diff_index",
    ] {
        app.status.clear();
        app.script_trust = None;
        app.run_git_action(action);
        assert_eq!(app.status, refused, "{action}");
        let prompt = app.script_trust.as_ref().expect("asked");
        assert_eq!(prompt.git_filter.as_deref(), Some("rot"));
        assert!(app.diff_view.is_none());
    }
    assert_eq!(git(&d, &["ls-files", "-s", "a.txt"]), before);
    assert_eq!(super::tests::text(&app), EDITED);

    app.script_trust_opened_at = None; // past the typed-ahead guard
    app.on_key(super::tests::ch('y'));
    assert_eq!(marked_lines(&mut app), [1, 4]);
    app.run_git_action("git.stage_hunk");
    assert_eq!(app.status, t!("status.hunk_staged").to_string());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_broken_filter_stages_nothing() {
    let (d, mut app) = filtered("filter-broken", "*.txt filter=rot\n", FIVE.as_bytes());
    trust(&mut app);
    git(&d, &["config", "filter.rot.smudge", "exit 1"]);
    app.refresh_git();
    let before = git(&d, &["ls-files", "-s", "a.txt"]);
    set_text(&mut app, EDITED);
    goto_line(&mut app, 1);
    assert_eq!(marked_lines(&mut app), Vec::<usize>::new());
    app.run_git_action("git.stage_hunk");
    assert_eq!(
        app.status,
        t!("status.git_filter_failed", filter = "rot").to_string()
    );
    assert!(app.script_trust.is_none(), "trust would not help");
    assert_eq!(git(&d, &["ls-files", "-s", "a.txt"]), before);
    let _ = std::fs::remove_dir_all(d);
}

/// Line ends git converts are no change, whichever of the two the working
/// file has, and need no trust.
#[test]
fn converted_line_ends_are_not_changes() {
    let crlf = FIVE.replace('\n', "\r\n");
    for (i, body) in [crlf.as_str(), FIVE].into_iter().enumerate() {
        let tag = format!("filter-eol-{i}");
        let (d, mut app) = filtered(&tag, "*.txt text eol=crlf\n", body.as_bytes());
        assert_eq!(marked_lines(&mut app), Vec::<usize>::new(), "{body:?}");
        set_text(&mut app, &body.replace("two", "TWO"));
        assert_eq!(marked_lines(&mut app), [1], "{body:?}");
        goto_line(&mut app, 1);
        app.run_git_action("git.stage_hunk");
        assert_eq!(app.status, t!("status.hunk_staged").to_string(), "{body:?}");
        assert_eq!(
            crate::git::index_blob(&d, "a.txt").unwrap(),
            FIVE.replace("two", "TWO")
        );
        let _ = std::fs::remove_dir_all(d);
    }
}

/// CRLF that really is in the commit still shows when the buffer drops it.
#[test]
fn a_real_line_end_change_is_marked() {
    let (d, mut app) = filtered("filter-eol-real", "", b"one\r\ntwo\r\n");
    set_text(&mut app, "one\ntwo\n");
    assert_eq!(marked_lines(&mut app), [0, 1]);
    let _ = std::fs::remove_dir_all(d);
}

/// A file that is not UTF-8 is compared as the opener decoded it and staged in
/// its own encoding. Its other lines used to be staged with U+FFFD in them.
#[test]
fn a_file_in_another_encoding_keeps_it_in_the_index() {
    let latin = b"caf\xE9 au lait, d\xE9j\xE0 vu\ntwo\nthree\nfour\n";
    let (d, mut app) = filtered("filter-latin", "", latin);
    assert!(!app.editor.active_tab().unwrap().encoding.is_default());
    assert_eq!(marked_lines(&mut app), Vec::<usize>::new());
    let edited = super::tests::text(&app).replace("two", "TWO");
    set_text(&mut app, &edited);
    goto_line(&mut app, 1);
    app.run_git_action("git.stage_hunk");
    assert_eq!(app.status, t!("status.hunk_staged").to_string());
    let at = crate::git::BlobAt::Index;
    assert_eq!(
        crate::git::checked_out_blob(&d, "a.txt", at, crate::git::Filters::Refuse),
        crate::git::CheckedOut::Bytes(
            b"caf\xE9 au lait, d\xE9j\xE0 vu\nTWO\nthree\nfour\n".to_vec()
        )
    );
    // A character the encoding lacks is refused, not replaced.
    let kana = super::tests::text(&app).replace("four", "\u{3042}");
    set_text(&mut app, &kana);
    goto_line(&mut app, 3);
    let before = git(&d, &["ls-files", "-s", "a.txt"]);
    app.run_git_action("git.stage_hunk");
    assert!(app.status.contains('\u{3042}'), "{}", app.status);
    assert_eq!(git(&d, &["ls-files", "-s", "a.txt"]), before);
    let _ = std::fs::remove_dir_all(d);
}

/// The merge editor's sides are the working file's text, since its result is
/// saved there.
#[test]
fn the_merge_editor_shows_filtered_sides_as_text() {
    let d = repo("filter-merge", &[("seed.txt", "seed\n")]);
    git(&d, &["config", "filter.rot.clean", ROT13]);
    git(&d, &["config", "filter.rot.smudge", ROT13]);
    std::fs::write(d.join(".gitattributes"), "*.txt filter=rot\n").unwrap();
    let commit = |body: &str| {
        std::fs::write(d.join("a.txt"), body).unwrap();
        git(&d, &["add", "-A"]);
        git(&d, &["commit", "-q", "-m", "change"]);
    };
    commit("one\ntwo\nthree\n");
    git(&d, &["switch", "-q", "-c", "topic"]);
    commit("one\ntheirs\nthree\n");
    git(&d, &["switch", "-q", "main"]);
    commit("one\nyours\nthree\n");
    assert!(crate::git::run(&d, &["merge", "-q", "topic"]).is_err());

    let mut app = super::tests::app_at(&d);
    app.run_git_action("git.merge_editor");
    assert!(app.git_merge.is_none(), "not before trust");
    assert_eq!(
        app.status,
        t!("status.git_filter_untrusted", filter = "rot").to_string()
    );
    app.script_trust = None;
    trust(&mut app);
    app.run_git_action("git.merge_editor");
    let merge = app.git_merge.as_mut().expect("the merge editor");
    assert!(merge.has_base);
    merge.accept(crate::conflict_tool::merge::Choice::Theirs);
    assert_eq!(merge.result(), "one\ntheirs\nthree\n");
    let _ = std::fs::remove_dir_all(d);
}

/// T1087: what Vix asks git by itself (the status on opening a folder, the
/// marks, the inline blame) starts no program the repository names before the
/// workspace is trusted, and does after.
#[test]
fn an_untrusted_repository_starts_nothing_by_itself() {
    let (d, mut app) = filtered(
        "filter-planted",
        "*.txt filter=rot diff=rot\n",
        b"one\ntwo\n",
    );
    let marker = d.join(".git/planted");
    let command = format!("touch '{}'; {ROT13}", marker.display());
    for key in ["filter.rot.clean", "filter.rot.smudge", "diff.rot.textconv"] {
        git(&d, &["config", key, &command]);
    }
    // The same size, so git has to read it.
    std::fs::write(d.join("a.txt"), "one\nTWO\n").unwrap();
    app.settings.subsystems.inline_blame = true;
    let look = |app: &mut App| {
        app.refresh_git();
        app.start_git_refresh();
        app.wait_for_git_refresh();
        app.refresh_git_gutter();
        app.clear_inline_blame();
        app.wait_for_inline_blame();
        std::fs::remove_file(&marker).is_ok()
    };
    assert!(!look(&mut app));
    assert!(app.git_status.iter().any(|f| f.path == "a.txt"));
    trust(&mut app);
    assert!(look(&mut app), "the fixture works");
    let _ = std::fs::remove_dir_all(d);
}
