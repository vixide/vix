//! Run RIG, T1165: quitting and disconnecting with an open transaction.

use crate::app::{App, AppFlags};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

/// An app whose workbench is connected to a `SQLite` file, with a transaction
/// open that has inserted a row.
fn in_a_transaction(tag: &str) -> App {
    let dir = crate::app::cov4::temp(tag);
    let file = dir.join("fixture.db");
    let mut seed =
        crate::db::session::Session::connect(&format!("sqlite:{}?mode=rwc", file.display()), &[])
            .unwrap();
    seed.run("CREATE TABLE t (id INTEGER)").unwrap();
    drop(seed);
    let mut settings = crate::settings::Settings::default();
    settings.db_connections = vec![vix_settings::Connection {
        name: "fixture".to_string(),
        kind: vix_settings::Kind::Sqlite,
        file: file.display().to_string(),
        writable: true,
        ..vix_settings::Connection::default()
    }];
    let mut app = crate::app::cov4::app_with(&dir, settings);
    app.settings_path = Some(dir.join("vix-test-config.toml"));
    app.db_action("db.connections");
    app.db_key(key(KeyCode::Enter));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.db_connect_running() {
        app.poll_db_connect();
        assert!(std::time::Instant::now() < deadline, "connect stalled");
        std::thread::yield_now();
    }
    assert!(app.db_action("db.begin"));
    app
}

fn quits(app: &App) -> bool {
    app.flags.contains(AppFlags::SHOULD_QUIT)
}

fn connected(app: &App) -> bool {
    app.db.as_ref().is_some_and(|b| b.conn.is_some())
}

#[test]
fn quitting_offers_commit_rollback_or_stay() {
    let mut app = in_a_transaction("rig-quit-stay");
    app.run_action("file.quit");
    assert!(!quits(&app), "asks first");
    app.on_key(key(KeyCode::Esc));
    assert!(!quits(&app) && connected(&app), "stayed");
    // Answering later does not quit: the question was withdrawn.
    app.run_action("file.quit");
    app.on_key(key(KeyCode::Char('r')));
    assert!(quits(&app), "rolled back, then quit");
    assert!(app.db.is_none());
}

/// A context menu takes no text, and a pasted line break, replayed as
/// `Enter`, would run its selected item.
#[test]
fn a_paste_does_not_run_a_context_menu_item_over_the_workbench() {
    let mut app = in_a_transaction("rig-menu-paste");
    app.db.as_mut().unwrap().query = crate::db::editor::Query::from_text("select 1");
    app.db_key(key(KeyCode::F(5)));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.db_query_running() {
        app.poll_db_query();
        assert!(std::time::Instant::now() < deadline, "query stalled");
        std::thread::yield_now();
    }
    app.db_key(KeyEvent::new(KeyCode::F(10), KeyModifiers::SHIFT));
    assert!(app.context_menu.is_some(), "the grid's menu");
    app.on_paste("\n");
    assert!(app.context_menu.is_some(), "nothing was chosen");
}

#[test]
fn the_question_is_drawn_over_the_workbench() {
    let mut app = in_a_transaction("rig-drawn");
    app.db_action("db.disconnect");
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::ui::draw(&mut app, frame))
        .unwrap();
    let shown: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    for key in ["ui.db_tx_question", "ui.db_tx_keys"] {
        assert!(shown.contains(&*t!(key)), "{key}: {shown}");
    }
}

#[test]
fn disconnecting_asks_before_the_transaction_is_lost() {
    let mut app = in_a_transaction("rig-disconnect");
    app.db_action("db.disconnect");
    assert!(connected(&app), "asks first");
    app.on_key(key(KeyCode::Char('c')));
    assert!(!connected(&app), "committed, then disconnected");
}
