//! T631: several integrated terminals as tabs, their scrollback, and mouse
//! wheel scrolling. Real shells on real PTYs (Unix), like the T697 test.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

/// Type `line` and Enter into whatever takes keys.
fn run_line(app: &mut App, line: &str) {
    type_str(app, line);
    app.on_key(keycode(KeyCode::Enter));
}

/// Wait (10 s at most) until the terminal at tab `index` shows `want`.
fn until_tab_shows(app: &mut App, index: usize, want: &str) {
    wait_until(
        app,
        |_| {},
        |a| {
            a.terminal_screen_text_at(index)
                .is_some_and(|t| t.contains(want))
        },
        Duration::from_secs(10),
    );
}

/// Wait until the active terminal's screen has not changed for 300 ms (the
/// shell has drawn its next prompt), so scroll offsets are not bumped by
/// late output mid-assertion.
fn settle(app: &App) {
    let mut last = app.terminal_screen_text();
    let mut still = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(10);
    while still.elapsed() < Duration::from_millis(300) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        let now = app.terminal_screen_text();
        if now != last {
            last = now;
            still = Instant::now();
        }
    }
}

fn with_mods(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

/// Two terminals: each gets only its own keys; Ctrl+PgUp/PgDn and the
/// `terminal.*` actions switch; Ctrl+] hides without stopping either shell;
/// `terminal.close` stops the active one, and the overlay goes with the last.
#[test]
fn several_terminals_each_get_their_own_keys() {
    let dir = unique_dir("t631-tabs");
    let mut app = app_at(&dir);

    app.run_action("tools.terminal");
    assert_eq!(app.terminal_count(), 1);
    assert!(app.terminal_visible());
    app.run_action("terminal.new");
    assert_eq!(app.terminal_count(), 2);
    assert_eq!(app.terminal_active(), 1, "a new terminal is active");

    // `expr` prints a sum only the shell computes, never the typed echo.
    run_line(&mut app, "expr 111000 + 111");
    until_tab_shows(&mut app, 1, "111111");

    app.on_key(with_mods(KeyCode::PageUp, KeyModifiers::CONTROL));
    assert_eq!(app.terminal_active(), 0);
    run_line(&mut app, "expr 222000 + 222");
    until_tab_shows(&mut app, 0, "222222");
    let first = app.terminal_screen_text_at(0).unwrap();
    let second = app.terminal_screen_text_at(1).unwrap();
    assert!(!first.contains("111111"), "{first}");
    assert!(!second.contains("222222"), "{second}");

    app.on_key(with_mods(KeyCode::PageDown, KeyModifiers::CONTROL));
    assert_eq!(app.terminal_active(), 1);
    app.run_action("terminal.prev");
    assert_eq!(app.terminal_active(), 0);

    // Ctrl+] hides the overlay; both shells keep running.
    app.on_key(ctrl(']'));
    assert!(!app.terminal_visible());
    assert!(app.terminal_running());
    assert_eq!(app.terminal_count(), 2);
    app.run_action("tools.terminal");
    assert!(app.terminal_visible(), "shown again, not a third shell");
    assert_eq!(app.terminal_count(), 2);
    assert_eq!(app.terminal_active(), 0);

    app.run_action("terminal.next");
    app.run_action("terminal.close");
    assert_eq!(app.terminal_count(), 1);
    assert_eq!(app.terminal_active(), 0);
    assert!(
        app.terminal_screen_text()
            .is_some_and(|t| t.contains("222222")),
        "the first terminal is the one left"
    );
    app.run_action("terminal.close");
    assert_eq!(app.terminal_count(), 0);
    assert!(!app.terminal_visible());
    assert!(!app.terminal_running());
    // Nothing to close, switch or copy: no panic.
    app.run_action("terminal.close");
    app.run_action("terminal.next");
    app.run_action("terminal.copy");
    assert_eq!(app.terminal_count(), 0);
}

/// Shift+PgUp/PgDn page the scrollback, Shift+Home stops at the configured
/// cap, Shift+End and typing return to the live screen, and the wheel
/// scrolls three lines.
#[test]
fn the_scrollback_scrolls_and_is_capped() {
    let dir = unique_dir("t631-scroll");
    let mut settings = Settings::default();
    settings.terminal_scrollback = 100;
    let mut app = app_at_with(&dir, settings);
    app.run_action("tools.terminal");
    // Many more lines than the screen and the cap together; the marker is
    // computed, so only the shell's output can contain it.
    run_line(&mut app, "seq 1 400; expr 630000 + 1");
    until_tab_shows(&mut app, 0, "630001");
    settle(&app);
    assert_eq!(app.terminal_scroll_offset(), 0);

    let shift = |code| with_mods(code, KeyModifiers::SHIFT);
    // The PTY is 24 rows here (no frame drawn): a page is 23 lines.
    app.on_key(shift(KeyCode::PageUp));
    assert_eq!(app.terminal_scroll_offset(), 23);
    let back = app.terminal_screen_text().unwrap();
    assert!(
        !back.contains("630001"),
        "scrolled away from the end:\n{back}"
    );
    app.on_key(shift(KeyCode::PageDown));
    assert_eq!(app.terminal_scroll_offset(), 0);

    // The top of the scrollback is the cap, however much scrolled off.
    app.on_key(shift(KeyCode::Home));
    assert_eq!(app.terminal_scroll_offset(), 100);
    app.on_key(shift(KeyCode::End));
    assert_eq!(app.terminal_scroll_offset(), 0);

    // The wheel over the terminal's screen scrolls it.
    app.layout.terminal = Rect::new(1, 1, 78, 22);
    app.on_mouse(mouse(MouseEventKind::ScrollUp, 10, 10));
    assert_eq!(app.terminal_scroll_offset(), 3);
    app.on_mouse(mouse(MouseEventKind::ScrollDown, 10, 10));
    assert_eq!(app.terminal_scroll_offset(), 0);

    // Typing returns to the live screen first.
    app.on_key(shift(KeyCode::PageUp));
    assert!(app.terminal_scroll_offset() > 0);
    app.on_key(key(' '));
    assert_eq!(app.terminal_scroll_offset(), 0);
    app.run_action("terminal.close");
}

/// The (column, row) of the first screen cell where `needle` starts. Rows
/// are read with the same `row_text` the click handler uses: the text of
/// `terminal_screen_text` can drop a leading blank row, which would shift
/// every row index by one.
fn find_on_screen(app: &App, needle: &str) -> (u16, u16) {
    let term = app.terminals.active().expect("an active terminal");
    let (rows, _) = term.size();
    for row in 0..rows {
        let line = term.row_text(row);
        if let Some(byte) = line.find(needle) {
            let col = line[..byte].chars().count();
            return (u16::try_from(col).unwrap(), row);
        }
    }
    let screen = app.terminal_screen_text().unwrap_or_default();
    panic!("{needle:?} is not on the terminal screen:\n{screen}");
}

/// A Ctrl+click at (`col`, `row`) of the terminal's screen.
fn ctrl_click(app: &mut App, col: u16, row: u16) {
    app.layout.terminal = Rect::new(0, 0, 80, 24);
    let mut event = click(col, row);
    event.modifiers = KeyModifiers::CONTROL;
    app.on_mouse(event);
}

/// Ctrl+click on `path:line:col` in terminal output opens it there, resolved
/// against the shell's working directory, which OSC 7 keeps up to date (T666).
#[test]
fn ctrl_click_opens_a_path_line_resolved_against_the_osc7_directory() {
    let dir = unique_dir("t666-open");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("top.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(dir.join("sub/inner.txt"), "a\nb\ncc\nd\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("tools.terminal");

    // A path relative to the starting directory (the workspace root).
    // The `$((6*7))` is expanded only by the shell, so "now 42" appears on the
    // screen only once the command has really run, never in the typed echo.
    run_line(&mut app, "echo see top.txt:2:1 now $((6*7))");
    until_tab_shows(&mut app, 0, "top.txt:2:1 now 42");
    settle(&app);
    let (col, row) = find_on_screen(&app, "top.txt:2:1 now 42");
    ctrl_click(&mut app, col + 2, row);
    assert!(!app.terminal_visible(), "opening hides the overlay");
    assert!(
        app.editor
            .active_tab()
            .and_then(|t| t.path.as_ref())
            .is_some_and(|p| p.ends_with("top.txt"))
    );
    assert_eq!(app.editor.cursor_line(), 1);

    // After `cd sub` and an OSC 7 report, `inner.txt` resolves under `sub`.
    app.run_action("tools.terminal");
    run_line(&mut app, "cd sub");
    run_line(
        &mut app,
        r#"printf '\033]7;file://localhost%s\007' "$PWD"; echo at inner.txt:3 end $((6*7))"#,
    );
    // The OSC 7 precedes the echo in the same byte stream, so seeing the
    // computed "end 42" proves the new directory has been reported.
    until_tab_shows(&mut app, 0, "at inner.txt:3 end 42");
    settle(&app);
    let (col, row) = find_on_screen(&app, "at inner.txt:3 end 42");
    ctrl_click(&mut app, col + 5, row);
    assert!(
        app.editor
            .active_tab()
            .and_then(|t| t.path.as_ref())
            .is_some_and(|p| p.ends_with("sub/inner.txt")),
        "resolved against the OSC 7 directory: {:?}\n{}",
        app.editor.active_tab().and_then(|t| t.path.clone()),
        app.terminal_screen_text().unwrap_or_default()
    );
    assert_eq!(app.editor.cursor_line(), 2);

    // A click on plain words opens nothing and leaves the overlay alone.
    app.run_action("tools.terminal");
    let (col, row) = find_on_screen(&app, "at inner.txt:3 end 42");
    ctrl_click(&mut app, col, row);
    assert!(app.terminal_visible());
    app.run_action("terminal.close");
}

/// Send to Terminal sends the selection, or the current line, as a command.
#[test]
fn send_selection_runs_the_current_line_in_the_terminal() {
    let dir = unique_dir("t666-send");
    fs::write(dir.join("cmds.sh"), "echo first\nexpr 660000 + 6\n").unwrap();
    let mut app = app_at(&dir);
    app.editor.open(&dir.join("cmds.sh"), false).unwrap();
    app.editor.goto(2, Some(1), Rect::new(0, 0, 80, 24));
    assert_eq!(app.terminal_count(), 0);
    app.run_action("terminal.send_selection");
    assert_eq!(app.terminal_count(), 1, "a terminal is opened for it");
    assert!(app.terminal_visible());
    until_tab_shows(&mut app, 0, "660006");
    app.run_action("terminal.close");

    // Nothing to send without a buffer: no terminal, no panic.
    let mut empty = app_at(&dir);
    empty.run_action("terminal.send_selection");
    assert_eq!(empty.terminal_count(), 0);
}

/// An exited shell keeps its tab; Enter restarts it in place with the old
/// transcript above the new prompt; any other key closes it instead.
#[test]
fn an_exited_terminal_restarts_in_place_keeping_its_transcript() {
    let dir = unique_dir("t666-restart");
    let mut app = app_at(&dir);
    app.run_action("tools.terminal");
    run_line(&mut app, "expr 660000 + 60");
    until_tab_shows(&mut app, 0, "660060");
    run_line(&mut app, "exit");
    wait_until(
        &mut app,
        App::poll_terminal,
        |a| !a.terminal_alive(),
        Duration::from_secs(10),
    );
    assert_eq!(app.terminal_count(), 1, "the exited tab stays");
    assert!(app.terminal_visible());

    app.on_key(keycode(KeyCode::Enter));
    assert!(app.terminal_alive(), "Enter restarted the shell");
    assert_eq!(app.terminal_count(), 1);
    run_line(&mut app, "expr 770000 + 7");
    until_tab_shows(&mut app, 0, "770007");
    let screen = app.terminal_screen_text().unwrap();
    assert!(
        screen.contains("660060"),
        "the transcript is kept:\n{screen}"
    );

    // The explicit action restarts a live shell too.
    app.run_action("terminal.restart");
    assert!(app.terminal_alive());
    assert_eq!(app.terminal_count(), 1);

    // Another key on an exited terminal closes it.
    run_line(&mut app, "exit");
    wait_until(
        &mut app,
        App::poll_terminal,
        |a| !a.terminal_alive(),
        Duration::from_secs(10),
    );
    app.on_key(key('q'));
    assert_eq!(app.terminal_count(), 0);
    // Nothing to restart: no panic.
    app.run_action("terminal.restart");
}

/// A test's terminal runs `/bin/sh`, never the developer's `$SHELL` with its
/// start-up files and history (T934; `common::test_shell`).
#[test]
fn a_test_terminal_runs_bin_sh_not_the_developers_shell() {
    let dir = unique_dir("t934-shell");
    let mut app = app_at(&dir);
    app.run_action("tools.terminal");
    // `$0` is the program the PTY started; the shell expands it, so the
    // typed echo of the line never matches "now:".
    run_line(&mut app, r#"echo "now:$0:$((9*104))""#);
    until_tab_shows(&mut app, 0, "now:/bin/sh:936");
    app.run_action("terminal.close");
}

/// With capture off, Ctrl chords stay with the editor instead of reaching the
/// shell; toggling again gives them back (T666).
#[test]
fn key_capture_toggle_decides_who_gets_ctrl_chords() {
    let dir = unique_dir("t666-capture");
    let mut app = app_at(&dir);
    app.run_action("tools.terminal");
    type_str(&mut app, "expr 880000 +");
    app.on_key(ctrl('\\'));
    // Ctrl+A would move the shell's cursor to the line start (and break the
    // command); with capture off it must not get there.
    app.on_key(ctrl('a'));
    app.run_action("terminal.toggle_capture");
    type_str(&mut app, " 8");
    app.on_key(keycode(KeyCode::Enter));
    until_tab_shows(&mut app, 0, "880008");
    app.run_action("terminal.close");
}

/// T1048: a terminal names this Vix's forwarding socket, a live owner-only
/// socket, and gets none with `terminal_forward` off. The check is computed
/// by the shell, so the typed echo never matches.
#[cfg(unix)]
#[test]
fn a_terminal_names_the_socket_of_its_vix() {
    let dir = unique_dir("t1048-env");
    let mut app = app_at(&dir);
    let socket_dir = std::env::temp_dir().join(format!("vfi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&socket_dir);
    app.forward.dir = Some(socket_dir.clone());
    app.run_action("tools.terminal");
    run_line(
        &mut app,
        "test -S \"$VIX_FORWARD_SOCKET\" && expr 104800 + 48 && test \"$(ls -ld \"$(dirname \"$VIX_FORWARD_SOCKET\")\" | cut -c1-10)\" = drwx------ && expr 104800 + 49",
    );
    until_tab_shows(&mut app, 0, "104849");

    app.settings.editor_behavior.terminal_forward = false;
    app.run_action("terminal.new");
    run_line(
        &mut app,
        "test -z \"$VIX_FORWARD_SOCKET\" && expr 104800 + 50",
    );
    until_tab_shows(&mut app, 1, "104850");
    drop(app);
    let _ = std::fs::remove_dir_all(&socket_dir);
}

/// T1038: the commands a shell marks with OSC 133 (here printed by
/// `printf`, so the typed echo carries no marks) are jumped between, their
/// output selected and copied, and Ctrl+Up/Down walk them.
#[test]
fn marked_commands_are_jumped_to_selected_and_copied() {
    let dir = unique_dir("t1038-marks");
    let mut app = app_at(&dir);
    app.run_action("tools.terminal");
    app.run_action("terminal.copy_output");
    assert_eq!(app.status, t!("status.terminal_no_output").to_string());
    run_line(
        &mut app,
        r"printf '\033]133;A\007$ one\r\n\033]133;C\0071a\r\n1b\r\n\033]133;D;0\007\033]133;A\007$ two\r\n\033]133;C\0072a\r\n\033]133;D;1\007\033]133;A\007$ \n'",
    );
    wait_until(
        &mut app,
        |_| {},
        |a| {
            a.terminals
                .active()
                .is_some_and(|t| t.commands().len() >= 3)
        },
        Duration::from_secs(10),
    );
    settle(&app);
    let term = app.terminals.active().unwrap();
    let ran: Vec<_> = term
        .commands()
        .iter()
        .filter_map(vix::terminal::Command::status)
        .collect();
    assert_eq!(
        ran,
        [
            vix::terminal::CommandStatus::Succeeded,
            vix::terminal::CommandStatus::Failed(1)
        ],
        "{:?}",
        term.commands()
    );
    app.run_action("terminal.copy_output");
    assert_eq!(app.status, t!("status.terminal_output_copied").to_string());

    // Ctrl+Up twice reaches `one`; its output is selected and copied.
    app.on_key(with_mods(KeyCode::Up, KeyModifiers::CONTROL));
    app.run_action("terminal.prev_command");
    app.run_action("terminal.select_output");
    assert_eq!(
        app.status,
        t!("status.terminal_output_selected").to_string()
    );
    let term = app.terminals.active().unwrap();
    assert_eq!(term.copy_text().trim_end(), "1a\n1b");
    assert_eq!(term.copy_output().as_deref(), Some("1a\n1b"));
    // Ctrl+Down goes on to `two`, and typing returns to the live prompt.
    app.on_key(with_mods(KeyCode::Down, KeyModifiers::CONTROL));
    assert_eq!(
        app.terminals.active().unwrap().copy_output().as_deref(),
        Some("2a")
    );
    type_str(&mut app, " ");
    app.run_action("terminal.next_command");
    assert_eq!(
        app.terminals.active().unwrap().copy_output().as_deref(),
        Some("2a"),
        "back to the last command"
    );
    app.run_action("terminal.close");
}
