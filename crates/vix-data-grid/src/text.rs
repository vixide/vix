//! Measuring and fitting cell text by terminal display width (T1028).
//!
//! A cell is measured, padded and cut in terminal columns, not characters: a
//! CJK character or most emoji take two columns, a combining mark or a
//! zero-width joiner none. Cutting walks extended grapheme clusters, so a cut
//! never splits a wide character, a base from its combining marks, or a
//! zero-width-joiner emoji sequence; a cut cell ends in [`ELLIPSIS`].

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The mark that ends a cell cut to fit its column.
pub const ELLIPSIS: &str = "\u{2026}";

/// The display width of one grapheme cluster as the grid draws it: a control
/// character (a tab or a line break inside a quoted CSV cell) is drawn as one
/// space, everything else as `unicode-width` measures the cluster.
fn grapheme_width(g: &str) -> usize {
    if g.chars().any(char::is_control) {
        1
    } else {
        g.width()
    }
}

/// The grapheme cluster as it is drawn: control characters become a space so
/// a multi-line cell stays on its row.
fn grapheme_text(g: &str) -> &str {
    if g.chars().any(char::is_control) {
        " "
    } else {
        g
    }
}

/// The display width of `s` in terminal columns, summed over its grapheme
/// clusters (control characters count one column, as they are drawn).
///
/// A sum that does not fit in `usize` cannot come from a string in memory;
/// it is declared to be `usize::MAX` (GRID-F1).
#[must_use]
pub fn display_width(s: &str) -> usize {
    if is_plain_ascii(s) {
        return s.len();
    }
    s.graphemes(true)
        .try_fold(0usize, |acc, g| acc.checked_add(grapheme_width(g)))
        .unwrap_or(usize::MAX)
}

/// Pad or cut `s` to exactly `width` display columns.
///
/// Text that fits is padded with spaces. Text that does not is cut at a
/// grapheme-cluster boundary and ends in [`ELLIPSIS`]; when a wide cluster
/// would straddle the cut it is left out and the gap padded, so the result is
/// always exactly `width` columns wide. A width of zero gives an empty string.
///
/// # Examples
///
/// ```
/// use vix_data_grid::fit;
/// assert_eq!(fit("ab", 4), "ab  ");
/// assert_eq!(fit("abcdef", 4), "abc\u{2026}");
/// assert_eq!(fit("日本語", 4), "日\u{2026} ");
/// ```
#[must_use]
pub fn fit(s: &str, width: usize) -> String {
    let mut out = String::with_capacity(width.max(s.len()));
    if is_plain_ascii(s) {
        // One byte, one column: the common case, without segmenting.
        if s.len() <= width {
            out.push_str(s);
            pad(&mut out, crate::sub_or(width, s.len(), 0));
        } else if let Some(head) = width.checked_sub(1).and_then(|n| s.get(..n)) {
            out.push_str(head);
            out.push_str(ELLIPSIS);
        }
        return out;
    }
    let total = display_width(s);
    if total <= width {
        for g in s.graphemes(true) {
            out.push_str(grapheme_text(g));
        }
        pad(&mut out, crate::sub_or(width, total, 0));
        return out;
    }
    // Room for the text before the ellipsis (one column).
    let Some(room) = width.checked_sub(1) else {
        return out;
    };
    let mut used = 0usize;
    for g in s.graphemes(true) {
        let w = grapheme_width(g);
        match used.checked_add(w) {
            Some(next) if next <= room => {
                out.push_str(grapheme_text(g));
                used = next;
            }
            _ => break,
        }
    }
    out.push_str(ELLIPSIS);
    // `used <= room`, so the gap is what a skipped wide cluster left.
    pad(&mut out, crate::sub_or(room, used, 0));
    out
}

/// Printable ASCII only: one byte is one column and one grapheme.
fn is_plain_ascii(s: &str) -> bool {
    s.bytes().all(|b| (b' '..=b'~').contains(&b))
}

/// Append `n` spaces.
fn pad(out: &mut String, n: usize) {
    out.extend(std::iter::repeat_n(' ', n));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_pads_and_cuts_with_an_ellipsis() {
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("abcd", 4), "abcd");
        assert_eq!(fit("abcdef", 3), "ab\u{2026}");
        assert_eq!(fit("abc", 1), "\u{2026}");
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit("", 2), "  ");
    }

    #[test]
    fn cjk_is_two_columns_and_never_split() {
        assert_eq!(display_width("日本語"), 6);
        assert_eq!(fit("日本語", 6), "日本語");
        assert_eq!(fit("日本語", 8), "日本語  ");
        // Five columns: two characters (4) would leave no room for the
        // ellipsis, so one character, the ellipsis, and a pad.
        assert_eq!(fit("日本語", 5), "日本\u{2026}");
        assert_eq!(fit("日本語", 4), "日\u{2026} ");
        assert_eq!(fit("日本語", 2), "\u{2026} ");
        for w in 0..10 {
            assert_eq!(display_width(&fit("日本語abc", w)), w, "width {w}");
        }
    }

    #[test]
    fn emoji_combining_marks_and_zwj_sequences_stay_whole() {
        // An emoji is two columns.
        assert_eq!(display_width("😀"), 2);
        assert_eq!(fit("😀😀", 3), "😀\u{2026}");
        // `e` + combining acute is one column and one cluster.
        let combining = "e\u{301}e\u{301}e\u{301}";
        assert_eq!(display_width(combining), 3);
        assert_eq!(fit(combining, 2), "e\u{301}\u{2026}");
        // A family emoji is a zero-width-joiner sequence: one cluster.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(fit(&format!("{family}x"), 3), format!("{family}x"));
        let cut = fit(&format!("{family}{family}"), 3);
        assert!(cut.starts_with(family), "{cut:?}");
        assert!(cut.ends_with('\u{2026}'), "{cut:?}");
        for w in 0..8 {
            let s = format!("a{family}e\u{301}日😀");
            assert_eq!(display_width(&fit(&s, w)), w, "width {w}");
        }
    }

    #[test]
    fn control_characters_draw_as_one_space() {
        assert_eq!(display_width("a\nb"), 3);
        assert_eq!(fit("a\nb", 4), "a b ");
        assert_eq!(fit("a\tbcd", 3), "a \u{2026}");
    }

    // Equivalent mutant: `is_plain_ascii` always `false` only skips the
    // ASCII fast path; the general path fits the same text the same way.
}
