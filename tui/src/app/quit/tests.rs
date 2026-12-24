//! Quitting while an agent works (T1083).

use crate::app::acp::host_tests::{feed, started};
use crate::app::{App, AppFlags, ConfirmKind};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn quits(app: &App) -> bool {
    app.flags.contains(AppFlags::SHOULD_QUIT)
}

/// The open question's text, when it is this one.
fn question(app: &App) -> Option<String> {
    app.confirm
        .as_ref()
        .filter(|c| c.kind == ConfirmKind::QuitWhileAgentWorks)
        .map(|c| c.message.clone())
}

/// The running agent asks for a permission, so it waits for the user.
fn ask_permission(app: &mut App) {
    feed(
        app,
        vix_acp::Event::Permission {
            req_id: serde_json::json!(7),
            title: "Edit main.rs".into(),
            options: vec![vix_acp::PermOption {
                id: "allow".into(),
                name: "Allow".into(),
                kind: vix_acp::OptionKind::AllowOnce,
            }],
        },
    );
}

#[test]
fn an_idle_agent_or_none_asks_nothing() {
    let mut app = started("t1083-idle");
    app.run_action("file.quit");
    assert!(quits(&app) && question(&app).is_none());
}

#[test]
fn a_waiting_agent_is_named_and_cancel_is_the_default() {
    for answer in [KeyCode::Enter, KeyCode::Esc, KeyCode::Char('n')] {
        let mut app = started("t1083-cancel");
        ask_permission(&mut app);
        app.poll_acp();
        app.run_action("file.quit");
        assert!(!quits(&app));
        // Named by its program, "sleep" here, not by its whole command line.
        let expected = t!("confirm.quit_while_agent_works", agent = "sleep").to_string();
        assert_eq!(question(&app), Some(expected));
        // The question is in front of the permission prompt and the panel.
        app.on_key(key(answer));
        assert!(!quits(&app) && question(&app).is_none(), "{answer:?}");
        assert_eq!(app.status, t!("status.quit_cancelled").to_string());
        assert!(app.prompt.is_some(), "the permission is still asked");
    }
}

#[test]
fn yes_a_second_quit_key_or_a_second_request_quits() {
    let asked = |name: &str| {
        let mut app = started(name);
        app.settings.keymap = "vscode-macos".into();
        ask_permission(&mut app);
        app.run_action("file.quit");
        assert!(!quits(&app) && question(&app).is_some());
        app
    };
    let mut app = asked("t1083-yes");
    app.on_key(key(KeyCode::Char('x')));
    assert!(
        !quits(&app) && question(&app).is_some(),
        "x answers nothing"
    );
    app.on_key(key(KeyCode::Char('y')));
    assert!(quits(&app));

    let mut app = asked("t1083-chord");
    app.on_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL));
    assert!(quits(&app));

    // Closing a desktop window again runs the action again.
    let mut app = asked("t1083-window");
    app.run_action("file.quit");
    assert!(quits(&app));

    let mut app = started("t1083-force");
    ask_permission(&mut app);
    app.run_vim_command("qa!");
    assert!(quits(&app) && question(&app).is_none());
}

#[test]
fn unsaved_tabs_come_first_and_a_cancel_keeps_discarded_text() {
    let mut app = started("t1083-unsaved");
    ask_permission(&mut app);
    app.run_action("file.new");
    let area = app.editor_view();
    app.editor.insert_str("precious", area);
    assert!(app.editor.active_tab().unwrap().dirty);

    app.run_action("file.quit");
    assert!(app.unsaved.is_some() && question(&app).is_none());
    app.unsaved_key(key(KeyCode::Char('d')));
    assert!(app.unsaved.is_none() && question(&app).is_some());
    app.on_key(key(KeyCode::Esc));
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.dirty, "still unsaved, not forgotten");
    assert_eq!(tab.text(), "precious");

    // Asked again from the start, and yes quits.
    app.run_action("file.quit");
    app.unsaved_key(key(KeyCode::Char('d')));
    app.on_key(key(KeyCode::Char('y')));
    assert!(quits(&app));
}

#[cfg(feature = "ai-agents")]
#[test]
fn a_running_native_turn_asks_over_its_own_panel() {
    use crate::app::native_agents::tests::{choose, send_to_fake, trusted, wait};
    let (dir, mut app) = trusted("t1083-native");
    choose(&mut app, 1);
    app.run_action("file.quit");
    assert!(quits(&app), "an idle conversation asks nothing");
    app.flags.remove(AppFlags::SHOULD_QUIT);

    send_to_fake(&mut app, "stop");
    wait(&mut app, "the turn to start", |p| {
        p.panel.turns.iter().any(|t| t.text == "working")
    });
    app.run_action("file.quit");
    let name = app
        .native_panel
        .as_ref()
        .unwrap()
        .conversation
        .transcript
        .provider
        .name();
    let expected = t!("confirm.quit_while_agent_works", agent = name).to_string();
    assert_eq!(question(&app), Some(expected));
    app.on_key(key(KeyCode::Esc));
    assert!(!quits(&app) && app.native_panel.as_ref().unwrap().panel.busy);
    app.run_action("file.quit");
    app.on_key(key(KeyCode::Char('y')));
    assert!(quits(&app));
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
