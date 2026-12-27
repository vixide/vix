//! A save keeps what the person did not change: the table editor's dialect
//! (T1120), a CRLF file's line ends (T1123); and `Ctrl+D` reaches every match
//! (T1124). Each goes through the real `App` and reads the file back.

use crate::integration::common::{app_at, keycode, unique_dir};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::fs;
use std::path::PathBuf;
use vix::app::App;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn open(tag: &str, name: &str, body: &[u8]) -> (PathBuf, App) {
    let dir = unique_dir(tag);
    let file = dir.join(name);
    fs::write(&file, body).unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    draw(&mut app);
    (file, app)
}

/// Draw a frame, so the layout rectangles exist, and return the screen text.
fn draw(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal.draw(|f| vix::ui::draw(app, f)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

fn dirty(app: &App) -> bool {
    app.editor.active_tab().unwrap().dirty
}

fn clean_up(file: &std::path::Path) {
    fs::remove_dir_all(file.parent().unwrap()).ok();
}

/// T1120: opening the table editor and saving changes no byte and no dirty
/// mark, whatever the dialect, and even with the on-save cleanups on.
#[test]
fn saving_an_unchanged_table_changes_nothing() {
    for (i, (name, body)) in [
        ("t.csv", &b"a,b\r\n-5,+1\r\n"[..]),
        ("t.csv", b"a;b\n1,5;2\n"),
        ("t.csv", b"\"a\",\"b\"\n1,2"),
        ("t.csv", b"\xef\xbb\xbfa|b\n1|2\n"),
        ("t.tsv", b"a\tb\n1\t\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let (file, mut app) = open(&format!("t1120-same-{i}"), name, body);
        app.run_action("tools.edit_table");
        app.on_key(ctrl('s'));
        assert_eq!(fs::read(&file).unwrap(), body, "case {i}");
        assert!(!dirty(&app), "case {i}");
        clean_up(&file);
    }
}

/// T1120: an edited cell is the only change to the file.
#[test]
fn saving_an_edited_table_changes_only_the_cell() {
    let (file, mut app) = open("t1120-edit", "t.csv", b"a;b\r\n-5;\"x\"\r\n1;2");
    app.run_action("tools.edit_table");
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Right));
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(keycode(KeyCode::Backspace));
    app.on_key(keycode(KeyCode::Char('y')));
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(ctrl('s'));
    assert_eq!(fs::read(&file).unwrap(), b"a;b\r\n-5;\"y\"\r\n1;2");
    assert!(!dirty(&app));
    clean_up(&file);
}

/// T1120: a read-only tab is left as it is.
#[test]
fn a_read_only_tab_is_left_as_it_is() {
    let (file, mut app) = open("t1120-ro", "t.csv", b"a,b\n1,2\n");
    app.run_action("view.read_only");
    app.run_action("tools.edit_table");
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(keycode(KeyCode::Char('9')));
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(ctrl('s'));
    assert_eq!(app.editor.active_tab().unwrap().text(), "a,b\n1,2\n");
    assert!(!dirty(&app));
    assert_eq!(fs::read(&file).unwrap(), b"a,b\n1,2\n");
    clean_up(&file);
}

/// T1123: Enter, typing at the end of a line, a paste and the final newline
/// all use the file's CRLF.
#[test]
fn a_crlf_file_stays_crlf() {
    let (file, mut app) = open("t1123-crlf", "a.txt", b"one\r\ntwo");
    app.on_key(keycode(KeyCode::End));
    app.on_key(keycode(KeyCode::Char('!')));
    app.on_key(keycode(KeyCode::Enter));
    app.on_paste("x\ny\rz");
    app.on_key(ctrl('s'));
    assert_eq!(fs::read(&file).unwrap(), b"one!\r\nx\r\ny\r\nz\r\ntwo\r\n");
    clean_up(&file);
}

/// T1123: the status bar names both endings when the file has both.
#[test]
fn the_status_bar_says_mixed() {
    let (file, mut app) = open("t1123-mixed", "a.txt", b"one\ntwo\r\nthree\n");
    let screen = draw(&mut app);
    assert!(
        screen.contains(&vix_i18n::t!("ui.eol_mixed", locale = "en").to_string()),
        "{screen}"
    );
    clean_up(&file);
    let (file, mut app) = open("t1123-unmixed", "a.txt", b"one\r\ntwo\r\n");
    let screen = draw(&mut app);
    assert!(screen.contains("CRLF"), "{screen}");
    clean_up(&file);
}

/// T1123: `.editorconfig`'s `end_of_line` applies to a new file and to new
/// lines, and existing bytes are not converted.
#[test]
fn editorconfig_end_of_line_applies_to_new_files_and_lines() {
    let dir = unique_dir("t1123-editorconfig");
    fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\nend_of_line = crlf\n",
    )
    .unwrap();
    let new = dir.join("new.txt");
    fs::write(&new, "").unwrap();
    let old = dir.join("old.txt");
    fs::write(&old, "a\nb\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&new);
    draw(&mut app);
    for c in "ab".chars() {
        app.on_key(keycode(KeyCode::Char(c)));
    }
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(ctrl('s'));
    assert_eq!(fs::read(&new).unwrap(), b"ab\r\n");
    app.open_initial(&old);
    draw(&mut app);
    app.on_key(keycode(KeyCode::End));
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(ctrl('s'));
    assert_eq!(fs::read(&old).unwrap(), b"a\r\n\nb\n");

    // A buffer that was never a file gets the ending of the name it is saved as.
    let saved = dir.join("saved.txt");
    app.run_action("file.new");
    app.on_key(keycode(KeyCode::Char('q')));
    app.on_key(keycode(KeyCode::Enter));
    app.run_action("file.save_as");
    for c in saved.to_string_lossy().chars() {
        app.on_key(keycode(KeyCode::Char(c)));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(fs::read(&saved).unwrap(), b"q\r\n");
    fs::remove_dir_all(&dir).ok();
}

/// T1123: Vim's put and `r<CR>`, and wrapping in a block, do in a CRLF file
/// what they do in an LF one: the same lines and the same cursor.
#[test]
fn vim_and_block_edits_keep_crlf() {
    let quote = "tools.insert.block.quote";
    for (i, (keys, action)) in [
        ("yyp", ""),
        ("yyP", ""),
        ("vjyp", ""),
        ("lr\n", ""),
        ("", quote),
        ("vl", quote),
    ]
    .into_iter()
    .enumerate()
    {
        let run = |kind: &str, body: &[u8]| {
            let (file, mut app) = open(&format!("t1123-{kind}-{i}"), "a.txt", body);
            app.settings.keymap = "vi".to_string();
            for c in keys.chars() {
                let code = if c == '\n' {
                    KeyCode::Enter
                } else {
                    KeyCode::Char(c)
                };
                app.on_key(keycode(code));
            }
            if !action.is_empty() {
                app.run_action(action);
            }
            let tab = app.editor.active_tab().unwrap();
            let at = tab.editor.code_ref().point(tab.editor.get_cursor());
            let got = (tab.text(), at);
            clean_up(&file);
            got
        };
        let (lf, lf_at) = run("lf", b"abc\ndef\nghi\n");
        let (crlf, crlf_at) = run("crlf", b"abc\r\ndef\r\nghi\r\n");
        assert_ne!(lf, "abc\ndef\nghi\n", "case {i} edits");
        assert_eq!(crlf, lf.replace('\n', "\r\n"), "case {i}");
        assert_eq!(crlf_at, lf_at, "case {i} cursor");
    }
}

/// T1123: a block's markers carry a line break, which is still found (and so
/// taken off again) when the file's breaks are CRLF.
#[test]
fn a_block_wraps_and_unwraps_in_a_crlf_file() {
    let (file, mut app) = open("t1123-unwrap", "a.txt", b"abc\r\ndef");
    for want in ["#+BEGIN_QUOTE\r\nabc\r\ndef\r\n#+END_QUOTE", "abc\r\ndef"] {
        app.run_action("edit.select_all");
        app.run_action("tools.insert.block.quote");
        assert_eq!(app.editor.active_tab().unwrap().text(), want);
    }
    clean_up(&file);
}

/// T1124: repeated `Ctrl+D` selects every whole-word match, from any start.
#[test]
fn ctrl_d_reaches_every_match() {
    let (file, mut app) = open("t1124", "a.txt", b"id width id id\n");
    app.editor.active_tab_mut().unwrap().editor.set_cursor(14);
    for _ in 0..5 {
        app.run_action("spawn_multi_cursor");
    }
    let editor = &app.editor.active_tab().unwrap().editor;
    let mut got = editor.caret_selections();
    got.sort_unstable();
    assert_eq!(got, [(0, 2), (9, 11), (12, 14)]);
    clean_up(&file);
}
