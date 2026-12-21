//! Key and mouse encoding, and PTY error mapping, case by case.

use super::*;
use vt100::{MouseProtocolEncoding as Enc, MouseProtocolMode as Mode};

fn key(code: KeyCode) -> Vec<u8> {
    encode_key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn every_special_key_has_its_xterm_sequence() {
    let cases: [(KeyCode, &[u8]); 15] = [
        (KeyCode::Tab, b"\t"),
        (KeyCode::BackTab, b"\x1b[Z"),
        (KeyCode::Esc, b"\x1b"),
        (KeyCode::Down, b"\x1b[B"),
        (KeyCode::Right, b"\x1b[C"),
        (KeyCode::Left, b"\x1b[D"),
        (KeyCode::Home, b"\x1b[H"),
        (KeyCode::End, b"\x1b[F"),
        (KeyCode::PageUp, b"\x1b[5~"),
        (KeyCode::PageDown, b"\x1b[6~"),
        (KeyCode::Delete, b"\x1b[3~"),
        (KeyCode::Insert, b"\x1b[2~"),
        (KeyCode::F(1), b"\x1bOP"),
        (KeyCode::F(5), b"\x1b[15~"),
        (KeyCode::F(12), b"\x1b[24~"),
    ];
    for (code, bytes) in cases {
        assert_eq!(key(code), bytes, "{code:?}");
    }
    for (n, bytes) in [
        (2u8, &b"\x1bOQ"[..]),
        (3, b"\x1bOR"),
        (4, b"\x1bOS"),
        (6, b"\x1b[17~"),
        (7, b"\x1b[18~"),
        (8, b"\x1b[19~"),
        (9, b"\x1b[20~"),
        (10, b"\x1b[21~"),
        (11, b"\x1b[23~"),
    ] {
        assert_eq!(key(KeyCode::F(n)), bytes, "F{n}");
    }
    assert_eq!(key(KeyCode::F(13)), Vec::<u8>::new());
    assert_eq!(key(KeyCode::Null), Vec::<u8>::new());
}

#[test]
fn mouse_buttons_wheel_motion_and_modifiers_encode_per_xterm() {
    let mods = KeyModifiers::NONE;
    let sgr = |mode, kind, m| encode_mouse(mode, Enc::Sgr, kind, 0, 0, m);
    assert_eq!(
        sgr(
            Mode::PressRelease,
            MouseEventKind::Down(MouseButton::Middle),
            mods
        ),
        b"\x1b[<1;1;1M"
    );
    assert_eq!(
        sgr(
            Mode::PressRelease,
            MouseEventKind::Down(MouseButton::Right),
            mods
        ),
        b"\x1b[<2;1;1M"
    );
    assert_eq!(
        sgr(Mode::Press, MouseEventKind::ScrollUp, mods),
        b"\x1b[<64;1;1M"
    );
    assert_eq!(
        sgr(Mode::Press, MouseEventKind::ScrollDown, mods),
        b"\x1b[<65;1;1M"
    );
    assert_eq!(
        sgr(
            Mode::PressRelease,
            MouseEventKind::Up(MouseButton::Left),
            mods
        ),
        b"\x1b[<0;1;1m"
    );
    assert_eq!(
        sgr(
            Mode::ButtonMotion,
            MouseEventKind::Drag(MouseButton::Left),
            mods
        ),
        b"\x1b[<32;1;1M"
    );
    assert_eq!(
        sgr(Mode::AnyMotion, MouseEventKind::Moved, mods),
        b"\x1b[<35;1;1M"
    );
    // Motion without a motion mode is not reported.
    assert_eq!(
        sgr(Mode::PressRelease, MouseEventKind::Moved, mods),
        Vec::<u8>::new()
    );
    assert_eq!(
        sgr(
            Mode::PressRelease,
            MouseEventKind::Drag(MouseButton::Left),
            mods
        ),
        Vec::<u8>::new()
    );
    // Shift 4, Alt 8, Control 16 add up.
    let all = KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL;
    assert_eq!(
        sgr(
            Mode::PressRelease,
            MouseEventKind::Down(MouseButton::Left),
            all
        ),
        b"\x1b[<28;1;1M"
    );
    // Legacy encoding reports every release as button 3.
    let legacy = encode_mouse(
        Mode::PressRelease,
        Enc::Default,
        MouseEventKind::Up(MouseButton::Right),
        0,
        0,
        mods,
    );
    assert_eq!(legacy, vec![0x1b, b'[', b'M', 32 + 3, 33, 33]);
}

#[test]
fn find_sub_handles_empty_and_missing_needles() {
    assert_eq!(find_sub(b"abc", b""), None);
    assert_eq!(find_sub(b"abc", b"bc"), Some(1));
    assert_eq!(find_sub(b"abc", b"x"), None);
}

#[test]
fn pty_errors_become_io_errors_with_their_message() {
    let e = to_io(&anyhow::anyhow!("no pty"));
    assert_eq!(e.to_string(), "no pty");
}

#[cfg(unix)]
#[test]
fn open_applies_active_project_env_set_and_unset() {
    use std::time::{Duration, Instant};
    let mut vars = std::collections::BTreeMap::new();
    vars.insert(
        "VIX_TERM_COV_SET".to_string(),
        Some("ok-from-project".to_string()),
    );
    vars.insert("HOME".to_string(), None);
    vix_project_env::set_active(Some(vix_project_env::ProjectEnv::new(
        vix_project_env::Source::Custom,
        vars,
    )));
    // One child reports both variables, then stays alive (`exec cat`).
    // A child that printed and exited at once (`printenv`) raced on a
    // loaded macOS: when it closed the PTY before the reader thread read
    // its line, the line was gone and the screen stayed empty. And the
    // unset check was `printenv HOME` printing nothing, which could not
    // tell a removed variable from lost output.
    let term = Terminal::open_command(
        "/bin/sh",
        &[
            "-c",
            "echo \"set=${VIX_TERM_COV_SET-none} home=${HOME-none} end\"; exec cat",
        ],
        std::path::Path::new("/"),
        5,
        60,
        0,
    );
    vix_project_env::set_active(None);
    let term = term.unwrap();
    let screen = || term.parser.lock().unwrap().screen().contents();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !screen().contains(" end") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = screen();
    // The child sees the project's variable, and not the one it unsets.
    assert!(text.contains("set=ok-from-project "), "{text:?}");
    assert!(text.contains("home=none end"), "HOME leaked: {text:?}");
}
