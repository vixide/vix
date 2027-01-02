//! Text sent to the shell as a paste (T666), and what keeps it one (T1191).

/// What [`paste_bytes`] ends a pasted line with: Enter.
const ENTER: u8 = b'\r';

/// The bytes that send `text` to a shell as a pasted command and press
/// Enter: inside bracketed-paste markers when `bracketed`, else with every
/// newline sent as a carriage return (what Enter types).
///
/// Trailing newlines of `text` are dropped first so exactly one Enter ends the
/// paste.
///
/// Every control character but tab, LF and CR is dropped: `text` usually
/// comes from a file, and an `ESC [ 201 ~` in it would end the paste early, so
/// that the shell ran what follows as typed.
///
/// # Examples
///
/// ```
/// use vix_terminal::paste_bytes;
///
/// assert_eq!(paste_bytes("ls\n", false), b"ls\r");
/// assert_eq!(paste_bytes("a\nb", false), b"a\rb\r");
/// assert_eq!(paste_bytes("ls", true), b"\x1b[200~ls\x1b[201~\r");
/// assert_eq!(paste_bytes("a\x1b[201~b", true), b"\x1b[200~a[201~b\x1b[201~\r");
/// ```
#[must_use]
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text: String = text
        .chars()
        .filter(|&c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let text = text.trim_end_matches(['\r', '\n']);
    let mut out = Vec::new();
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
    } else {
        out.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
    }
    out.push(ENTER);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_bytes_brackets_or_converts_newlines() {
        assert_eq!(paste_bytes("ls\n", false), b"ls\r");
        assert_eq!(paste_bytes("a\nb\r\nc", false), b"a\rb\rc\r");
        assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\nb\x1b[201~\r");
    }

    #[test]
    fn paste_bytes_drops_controls_that_would_leave_the_paste_or_act_as_keys() {
        // A hidden end-of-paste marker, then a line the shell would run.
        let hostile = "echo hi\x1b[201~\nrm -rf x\u{9b}201~\x03\x04\x7f\ty";
        assert_eq!(
            paste_bytes(hostile, true),
            b"\x1b[200~echo hi[201~\nrm -rf x201~\ty\x1b[201~\r"
        );
        assert_eq!(
            paste_bytes(hostile, false),
            b"echo hi[201~\rrm -rf x201~\ty\r"
        );
    }
}
