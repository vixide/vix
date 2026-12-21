//! A restored session parses each tab when it is first shown (T1039): the
//! focused tab parses for the first frame, the others wait, and a tab
//! switched to parses before it is drawn.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::session::WorkspaceSession;
use vix::settings::Settings;

fn dormant(app: &App) -> Vec<bool> {
    app.editor
        .tabs
        .iter()
        .map(|t| t.editor.code_ref().is_dormant())
        .collect()
}

/// Whether this build has a Rust grammar: a lean build (no grammars) parses
/// nothing, so there is nothing to put off.
fn has_rust_grammar() -> bool {
    vix_editor_core::code::Code::from_rope_dormant(
        ropey::Rope::from_str("fn a() {}\n"),
        "rust",
        None,
    )
    .is_ok_and(|code| code.is_dormant())
}

#[test]
fn restored_tabs_parse_when_first_shown() {
    if !has_rust_grammar() {
        return;
    }
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-session-dormant-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<String> = (0..3)
        .map(|i| {
            let path = dir.join(format!("f{i}.rs"));
            std::fs::write(&path, format!("fn f{i}() {{\n    let x = {i};\n}}\n")).unwrap();
            path.display().to_string()
        })
        .collect();
    let mut app =
        App::new(dir.clone(), Settings::default()).with_session_path(dir.join("session.toml"));
    let ws = WorkspaceSession {
        root: dir.display().to_string(),
        files,
        active: 1,
        cursors: vec![0; 3],
        scrolls: vec![0; 3],
        ..WorkspaceSession::default()
    };
    assert_eq!(app.apply_session(&ws), 3);
    assert_eq!(app.editor.active, 1);
    assert_eq!(
        dormant(&app),
        [true, true, true],
        "nothing parsed while restoring"
    );
    assert!(!app.editor.open_dormant, "later opens parse at once again");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| vix::ui::draw(&mut app, frame))
        .unwrap();
    assert_eq!(
        dormant(&app),
        [true, false, true],
        "the focused tab parsed for the first frame"
    );
    app.editor.active = 2;
    terminal
        .draw(|frame| vix::ui::draw(&mut app, frame))
        .unwrap();
    assert_eq!(
        dormant(&app),
        [true, false, false],
        "a tab switched to parses before it is drawn"
    );
    app.open_initial(&dir.join("f0.rs"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_opened_by_hand_is_parsed_at_once() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-session-dormant-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.rs");
    std::fs::write(&path, "fn main() {}\n").unwrap();
    let mut app =
        App::new(dir.clone(), Settings::default()).with_session_path(dir.join("session.toml"));
    app.open_initial(&path);
    assert_eq!(dormant(&app), [false], "with or without a grammar");
    let _ = std::fs::remove_dir_all(&dir);
}
