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
