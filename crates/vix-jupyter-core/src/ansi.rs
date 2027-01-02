//! ANSI escape stripping for kernel tracebacks.
//!
//! IPython colors its tracebacks with SGR sequences (`ESC [ 0;31m`). Vix
//! shows plain text, so [`strip_ansi`] removes every escape sequence: CSI
//! (`ESC [` … final byte), OSC (`ESC ]` … BEL or `ESC \`), and two-byte
//! `ESC x` sequences. It also drops the other C0 control characters except
//! newline and tab, and the 8-bit CSI (`U+009B`), so a hostile kernel cannot
//! move the cursor or retitle the terminal through Vix.
//!
//! [`visible_controls`] is for text printed straight to a terminal, where a
//! control character must neither act nor vanish: it is shown instead.

/// `text` with every ANSI escape sequence and stray control character
/// removed.
#[must_use]
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameter and intermediate bytes, then one final byte.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC (and DCS/PM/APC): up to BEL or ST (`ESC \`).
                Some(']' | 'P' | '^' | '_') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{07}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                // A two-byte sequence, or a lone ESC at the end.
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            // Every other control character goes, CR included: a CRLF keeps
            // its LF, and a bare CR (a progress-bar redraw) is dropped.
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// `text` with every control character shown rather than sent: a C0 control as
/// its picture (`ESC` is `␛`), DEL as `␡`, and a C1 control as `U+FFFD`.
/// Newlines, tabs and the CR of a CRLF stay. Use it on a file's text before
/// printing it: a terminal answers some sequences by typing at the keyboard.
#[must_use]
pub fn visible_controls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let shown = match c {
            '\n' | '\t' => c,
            '\r' if chars.peek() == Some(&'\n') => c,
            '\u{0}'..='\u{1f}' => {
                char::from_u32(0x2400 | u32::from(c)).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            '\u{7f}' => '\u{2421}',
            c if c.is_control() => char::REPLACEMENT_CHARACTER,
            c => c,
        };
        out.push(shown);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_controls_leaves_nothing_a_terminal_acts_on() {
        assert_eq!(
            visible_controls("a\u{1b}[6n \u{9b}6n\u{7}\u{7f}"),
            "a␛[6n \u{fffd}6n␇␡"
        );
        assert_eq!(visible_controls("é\t1\r\n2\r3\n"), "é\t1\r\n2␍3\n");
        let every: String = ('\u{0}'..='\u{ff}').collect();
        assert!(
            visible_controls(&every)
                .chars()
                .all(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        );
    }

    #[test]
    fn sgr_removed() {
        assert_eq!(
            strip_ansi("\u{1b}[0;31mZeroDivisionError\u{1b}[0m: x"),
            "ZeroDivisionError: x"
        );
    }

    #[test]
    fn osc_title_removed() {
        assert_eq!(strip_ansi("a\u{1b}]0;pwned\u{07}b"), "ab");
        assert_eq!(
            strip_ansi("a\u{1b}]8;;http://x\u{1b}\\link\u{1b}]8;;\u{1b}\\b"),
            "alinkb"
        );
    }

    #[test]
    fn controls_and_cr() {
        assert_eq!(strip_ansi("a\r\nb\rc\u{8}\u{9b}d\te"), "a\nbcd\te");
    }

    #[test]
    fn truncated_sequences_do_not_panic() {
        assert_eq!(strip_ansi("x\u{1b}"), "x");
        assert_eq!(strip_ansi("x\u{1b}[31"), "x");
        assert_eq!(strip_ansi("x\u{1b}]title"), "x");
    }

    #[test]
    fn plain_text_unchanged() {
        assert_eq!(strip_ansi("héllo — world"), "héllo — world");
    }
}
