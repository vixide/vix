//! Input encoders: a key event as the bytes a terminal sends for it, and a
//! mouse event in the protocol the child asked for. Pure, unit-tested in
//! `lib.rs` without a PTY.

use vix_input::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

/// Encode a mouse event at screen cell (`col`, `row`) for a child that set
/// `mode` and `encoding` (xterm's protocol: the legacy bytes, UTF-8, or SGR).
/// Empty when the mode does not report this kind of event.
#[expect( // SMELL(moved from lib.rs with encode_mouse; the RCA-EXC-2 proof below)
    clippy::arithmetic_side_effects,
    reason = "RCA-EXC-2: the button code is at most 67 plus the 28 of the modifier bits, and x and y are a u16 plus 1 in a u32, so no sum below leaves u32"
)]
#[must_use]
pub fn encode_mouse(
    mode: vt100::MouseProtocolMode,
    encoding: vt100::MouseProtocolEncoding,
    kind: MouseEventKind,
    col: u16,
    row: u16,
    modifiers: KeyModifiers,
) -> Vec<u8> {
    use vt100::MouseProtocolMode as Mode;
    let button = |b: MouseButton| match b {
        MouseButton::Left => 0u32,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    // (button code, whether it is a release)
    // Arm order matters: presses and the wheel are reported in every mode but
    // `None`; the `Mode::Press` guard then rejects releases and motion; the rest
    // depend on the finer modes.
    let (mut code, release) = match (mode, kind) {
        (Mode::None, _) => return Vec::new(),
        (_, MouseEventKind::Down(b)) => (button(b), false),
        (_, MouseEventKind::ScrollUp) => (64, false),
        (_, MouseEventKind::ScrollDown) => (65, false),
        (Mode::Press, _) => return Vec::new(),
        (_, MouseEventKind::Up(b)) => (button(b), true),
        (Mode::ButtonMotion | Mode::AnyMotion, MouseEventKind::Drag(b)) => (button(b) + 32, false),
        (Mode::AnyMotion, MouseEventKind::Moved) => (3 + 32, false),
        _ => return Vec::new(),
    };
    // xterm modifier bits: Shift 4, Meta/Alt 8, Control 16.
    if modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    // Protocol coordinates are 1-based; ours are 0-based cells.
    let (x, y) = (u32::from(col) + 1, u32::from(row) + 1);
    if encoding == vt100::MouseProtocolEncoding::Sgr {
        let end = if release { 'm' } else { 'M' };
        return format!("\x1b[<{code};{x};{y}{end}").into_bytes();
    }
    // The legacy encodings report any release as button 3.
    if release {
        code |= 3;
    }
    let mut out = b"\x1b[M".to_vec();
    // Legacy encodings add 32 to every field so it is a printable byte. The
    // default encoding saturates at 255 (cells past column 222 are
    // unrepresentable); UTF-8 extends to 2047.
    for v in [code, x, y] {
        let v = v + 32;
        if encoding == vt100::MouseProtocolEncoding::Utf8 {
            let c = char::from_u32(v.min(2047)).unwrap_or(' ');
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        } else {
            out.push(u8::try_from(v).unwrap_or(u8::MAX));
        }
    }
    out
}

/// Encode a key event into the byte sequence a terminal expects.
///
/// Covers printable characters (UTF-8), Ctrl+letter control bytes, Alt as an
/// `ESC` prefix, the cursor/editing keys and F1-F12 in xterm's normal (not
/// application-cursor) form. Unmapped keys encode to an empty `Vec`. Shift and
/// other modifiers on non-character keys are not encoded.
///
/// # Examples
///
/// ```
/// use vix_input::{KeyCode, KeyEvent, KeyModifiers};
/// use vix_terminal::encode_key;
///
/// let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
/// assert_eq!(encode_key(ctrl_c), [0x03]);
/// let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
/// assert_eq!(encode_key(up), b"\x1b[A");
/// ```
#[must_use]
pub fn encode_key(key: KeyEvent) -> Vec<u8> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let mut out: Vec<u8> = match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                // Control combos collapse to the low control byte (Ctrl-A = 0x01).
                // The `as u8` truncation is only meaningful for ASCII letters and
                // `@[\]^_`; other characters produce an arbitrary control byte.
                // Only `@` through `_` (and so the letters) have a control byte; any
                // other character is sent as itself, not as an arbitrary byte.
                if let Some(b) = u8::try_from(c.to_ascii_uppercase())
                    .ok()
                    .and_then(|upper| upper.checked_sub(b'@'))
                    .filter(|b| *b < 0x20)
                {
                    vec![b]
                } else {
                    let mut s = [0u8; 4];
                    c.encode_utf8(&mut s).as_bytes().to_vec()
                }
            } else {
                let mut s = [0u8; 4];
                c.encode_utf8(&mut s).as_bytes().to_vec()
            }
        }
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::F(n) => function_key(n),
        _ => Vec::new(),
    };
    // Alt prefixes the sequence with ESC, the usual "meta" convention. Bare
    // Esc is exempt: `ESC ESC` would read as a different key to most programs.
    if alt && !out.is_empty() && !matches!(key.code, KeyCode::Esc) {
        let mut prefixed = vec![0x1b];
        prefixed.append(&mut out);
        return prefixed;
    }
    out
}

/// Byte sequence for function key `n` (F1–F12); empty beyond F12.
fn function_key(n: u8) -> Vec<u8> {
    match n {
        1 => b"\x1bOP".to_vec(),
        2 => b"\x1bOQ".to_vec(),
        3 => b"\x1bOR".to_vec(),
        4 => b"\x1bOS".to_vec(),
        5 => b"\x1b[15~".to_vec(),
        6 => b"\x1b[17~".to_vec(),
        7 => b"\x1b[18~".to_vec(),
        8 => b"\x1b[19~".to_vec(),
        9 => b"\x1b[20~".to_vec(),
        10 => b"\x1b[21~".to_vec(),
        11 => b"\x1b[23~".to_vec(),
        12 => b"\x1b[24~".to_vec(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn ctrl_backtick_has_no_control_byte_and_is_sent_as_itself() {
        let key = KeyEvent::new(KeyCode::Char('`'), KeyModifiers::CONTROL);
        assert_eq!(encode_key(key), b"`");
        let key = KeyEvent::new(KeyCode::Char('_'), KeyModifiers::CONTROL);
        assert_eq!(encode_key(key), [0x1f]);
    }
}
