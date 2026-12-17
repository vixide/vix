//! How the text area draws a character that has no glyph of its own
//! (T1036). A form feed, VT, NEL, U+2028 and U+2029 are text in a line, not
//! line breaks, so they need a visible cell: the terminal would drop a
//! control character (`ratatui` skips them) and shift the rest of the line
//! one column left of where the cursor math puts it.

/// `c` as the text area draws it: a C0 control character as its control
/// picture (U+2400 to U+241F, so a form feed is `␌` and VT `␋`), DEL as
/// `␡`, NEL, U+2028 and U+2029 as `␤` (U+2424 SYMBOL FOR NEWLINE), and any
/// other character as itself. A tab, CR and LF are left alone: the callers
/// draw a tab as a space or an arrow, and CR and LF only reach them as a
/// line's end.
#[must_use]
pub(crate) fn control_picture(c: char) -> char {
    match c {
        '\t' | '\n' | '\r' => c,
        '\u{0}'..='\u{1f}' => char::from_u32(0x2400 | u32::from(c)).unwrap_or(c),
        '\u{7f}' => '\u{2421}',
        '\u{85}' | '\u{2028}' | '\u{2029}' => '\u{2424}',
        other => other,
    }
}

/// `c` as the text area draws it with whitespace hidden: a tab as one
/// space (one cell, as the layout counts it), anything else as
/// [`control_picture`] draws it.
#[must_use]
pub(crate) fn shown_char(c: char) -> char {
    if c == '\t' { ' ' } else { control_picture(c) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_become_their_pictures_and_text_stays() {
        assert_eq!(control_picture('\u{0C}'), '\u{240C}');
        assert_eq!(control_picture('\u{0B}'), '\u{240B}');
        assert_eq!(control_picture('\u{0}'), '\u{2400}');
        assert_eq!(control_picture('\u{1b}'), '\u{241B}');
        assert_eq!(control_picture('\u{7f}'), '\u{2421}');
        for c in ['\u{85}', '\u{2028}', '\u{2029}'] {
            assert_eq!(control_picture(c), '\u{2424}');
        }
        for c in ['\t', '\n', '\r', 'a', ' ', '日'] {
            assert_eq!(control_picture(c), c);
        }
        assert_eq!(shown_char('\t'), ' ');
        assert_eq!(shown_char('\u{0C}'), '\u{240C}');
        assert_eq!(shown_char('x'), 'x');
    }
}
