//! Hunks of the line diff between the committed text and the current
//! buffer, and the line cut they are indexed by: lines end at `\n`, at
//! `\r\n` and at a lone `\r`, as `similar`'s line diff and the editor end
//! them (T1036).

use super::span_end;

/// Split `text` into its lines, each keeping its line end, cutting where the
/// editor and [`hunks`] cut: at `\n`, at `\r\n` and at a lone `\r` (T1036).
/// A last line without a line end is kept; empty text has no lines.
///
/// Use this, not `split_inclusive('\n')`, for any text indexed by a
/// [`Hunk`]'s line numbers (revert, stage and unstage hunk), or a file with
/// lone-CR (classic Mac OS) line ends is cut at the wrong places.
#[must_use]
pub fn split_lines(text: &str) -> Vec<&str> {
    similar::DiffableStr::tokenize_lines(text)
}

/// How many lines [`split_lines`] cuts `text` into, without allocating.
#[must_use]
pub fn line_count(text: &str) -> usize {
    let bytes = text.as_bytes();
    // A CR ends a line (alone, or as the first half of CRLF); an LF ends one
    // unless a CR just did. A last line without a line end counts too.
    let previous = std::iter::once(&0u8).chain(bytes);
    let ends = bytes
        .iter()
        .zip(previous)
        .map(|(&b, &before)| b == b'\r' || (b == b'\n' && before != b'\r'));
    let unended = !text.is_empty() && !text.ends_with(['\n', '\r']);
    ends.chain(std::iter::once(unended))
        .filter(|&end| end)
        .count()
}

/// A contiguous changed region between the committed text and the current
/// buffer, for hunk navigation and revert.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hunk {
    /// First current-buffer line (0-based) the hunk covers.
    pub current_start: usize,
    /// One past the last current line the hunk covers. Equal to `current_start`
    /// for a pure deletion (nothing remains in the current buffer there).
    pub current_end: usize,
    /// First HEAD line (0-based) the hunk's committed text begins at — used to
    /// locate the region when staging the hunk into the index.
    pub head_start: usize,
    /// The committed (HEAD) text for this region, with line endings, used to
    /// restore the hunk on revert. Empty for a pure addition.
    pub head_text: String,
}

impl Hunk {
    /// Whether current line `line` falls within this hunk (a pure deletion is
    /// matched at its single anchor line).
    #[must_use]
    pub fn contains(&self, line: usize) -> bool {
        if self.current_start == self.current_end {
            line == self.current_start
        } else {
            line >= self.current_start && line < self.current_end
        }
    }
}

/// Group the line diff between committed text (`head`) and the current buffer
/// into [`Hunk`]s — maximal runs of adjacent changed lines — in current-line
/// order. Pairs with [`diff_marks`](crate::diff_marks) (which colors individual gutter lines).
#[must_use]
pub fn hunks(head: &str, current: &str) -> Vec<Hunk> {
    use similar::{Algorithm, DiffOp, TextDiff};

    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_lines(head, current);
    let head_lines = split_lines(head); // the diff's own (T1036)
    let mut out: Vec<Hunk> = Vec::new();
    // Accumulated (new_lo, new_hi, old_lo, old_hi) for the run in progress.
    let mut run: Option<(usize, usize, usize, usize)> = None;

    let flush = |run: &mut Option<(usize, usize, usize, usize)>, out: &mut Vec<Hunk>| {
        if let Some((nlo, nhi, olo, ohi)) = run.take() {
            let head_text = head_lines.get(olo..ohi).map_or_default(<[&str]>::concat);
            out.push(Hunk {
                current_start: nlo,
                current_end: nhi,
                head_start: olo,
                head_text,
            });
        }
    };

    for op in diff.ops() {
        let (ni, nl, oi, ol) = match *op {
            DiffOp::Equal { .. } => {
                flush(&mut run, &mut out);
                continue;
            }
            DiffOp::Insert {
                new_index,
                new_len,
                old_index,
                ..
            } => (new_index, new_len, old_index, 0),
            DiffOp::Delete {
                new_index,
                old_index,
                old_len,
                ..
            } => (new_index, 0, old_index, old_len),
            DiffOp::Replace {
                new_index,
                new_len,
                old_index,
                old_len,
                ..
            } => (new_index, new_len, old_index, old_len),
        };
        run = Some(match run {
            Some((nlo, nhi, olo, ohi)) => (
                nlo.min(ni),
                nhi.max(span_end(ni, nl)),
                olo.min(oi),
                ohi.max(span_end(oi, ol)),
            ),
            None => (ni, span_end(ni, nl), oi, span_end(oi, ol)),
        });
    }
    flush(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    /// A hunk covers its start line up to, not including, its end line; a
    /// pure deletion only its anchor line.
    #[test]
    fn contains_stops_before_the_end_line() {
        let h = Hunk {
            current_start: 2,
            current_end: 4,
            head_start: 2,
            head_text: String::new(),
        };
        assert!(!h.contains(1) && h.contains(2) && h.contains(3) && !h.contains(4));
        let deletion = Hunk {
            current_start: 5,
            current_end: 5,
            head_start: 5,
            head_text: "x\n".into(),
        };
        assert!(deletion.contains(5) && !deletion.contains(6));
    }

    use super::*;

    #[test]
    fn hunks_groups_a_modified_line() {
        let h = hunks("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].current_start, 1);
        assert_eq!(h[0].current_end, 2);
        assert_eq!(h[0].head_text, "b\n");
        assert!(h[0].contains(1));
        assert!(!h[0].contains(0));
    }

    #[test]
    fn hunks_addition_has_empty_head_text() {
        let h = hunks("a\nc\n", "a\nb1\nb2\nc\n");
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].current_start, h[0].current_end), (1, 3));
        assert_eq!(h[0].head_text, ""); // pure addition restores to nothing
    }

    #[test]
    fn hunks_deletion_anchors_a_zero_width_range() {
        let h = hunks("a\nb\nc\n", "a\nc\n");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].current_start, h[0].current_end); // pure deletion
        assert_eq!(h[0].head_text, "b\n"); // reverting re-inserts the committed line
        assert!(h[0].contains(h[0].current_start));
    }

    #[test]
    fn hunks_finds_multiple_regions() {
        let h = hunks("a\nb\nc\nd\ne\n", "A\nb\nc\nD\ne\n");
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].current_start, 0);
        assert_eq!(h[1].current_start, 3);
    }

    #[test]
    fn split_lines_cuts_at_lf_crlf_and_a_lone_cr() {
        for (text, lines) in [
            ("", vec![]),
            ("a", vec!["a"]),
            ("a\nb\n", vec!["a\n", "b\n"]),
            ("a\r\nb\r\n", vec!["a\r\n", "b\r\n"]),
            ("a\rb\r", vec!["a\r", "b\r"]),
            ("a\nb\r\nc\rd", vec!["a\n", "b\r\n", "c\r", "d"]),
            ("\n\r\r\n\r", vec!["\n", "\r", "\r\n", "\r"]),
            ("a\u{0C}b\u{2028}c\n", vec!["a\u{0C}b\u{2028}c\n"]),
        ] {
            assert_eq!(split_lines(text), lines, "{text:?}");
            assert_eq!(line_count(text), lines.len(), "{text:?}");
            assert_eq!(split_lines(text).concat(), text);
        }
    }

    #[test]
    fn hunk_lines_index_split_lines_with_lone_crs() {
        let head = "one\rtwo\r\nthree\nfour\r";
        let current = "one\rTWO\r\nthree\nfour\r";
        let h = hunks(head, current);
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].current_start, h[0].current_end), (1, 2));
        assert_eq!(split_lines(current)[1], "TWO\r\n");
        assert_eq!(split_lines(head)[h[0].head_start], h[0].head_text);
    }

    #[test]
    fn hunks_identical_text_is_empty() {
        assert_eq!(hunks("x\ny\n", "x\ny\n"), [] as [Hunk; 0]);
    }
}
