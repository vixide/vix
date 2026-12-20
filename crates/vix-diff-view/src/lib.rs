//! Compare two texts: [`compare`] is the aligned two-pane model behind
//! side-by-side Compare Files (T660), and [`build`] is the unified diff for the
//! read-only overlay.
//!
//! Built on `similar`'s line diff with a small context radius, grouped into
//! hunks. Pure data (no IO, no terminal) so the layout is unit-testable; the host
//! owns scrolling and `ui` renders the colored lines. Spec:
//! `crates/vix-diff-view/spec/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

// `compare` documents itself with an inner `//!` block (T660).
pub mod compare;

/// The kind of a rendered diff line, selecting its color/prefix.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Unchanged context line.
    Context,
    /// Line present only in the new text (added).
    Add,
    /// Line present only in the old text (removed).
    Del,
    /// A separator between non-adjacent hunks.
    Sep,
}

/// One rendered diff line: its kind and text (without a trailing newline).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// What kind of line this is.
    pub kind: Kind,
    /// The line text, prefix not included (the renderer adds `+`/`-`/space).
    pub text: String,
    /// Char ranges within `text` that differ from the paired line (word-level
    /// emphasis). Empty for context/separator lines.
    pub emphasis: Vec<(usize, usize)>,
}

/// Build a unified diff (3 lines of context) from `old` to `new`. Returns an
/// empty vector when the texts are identical (the host shows its own "no
/// differences" message). Non-adjacent hunks are separated by one
/// [`Kind::Sep`] line. Changed lines carry char-range `emphasis` marking the
/// words that differ (word-level diff).
///
/// # Examples
///
/// ```
/// use vix_diff_view::{Kind, build};
///
/// let lines = build("a\nb\n", "a\nB\n");
/// assert!(lines.iter().any(|l| l.kind == Kind::Del && l.text == "b"));
/// assert!(lines.iter().any(|l| l.kind == Kind::Add && l.text == "B"));
/// assert!(build("same\n", "same\n").is_empty());
/// ```
#[must_use]
pub fn build(old: &str, new: &str) -> Vec<Line> {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(old, new);
    // `grouped_ops(3)` merges nearby changes and keeps 3 context lines either
    // side, like `diff -U3`; it is empty exactly when the texts are equal.
    let groups = diff.grouped_ops(3);
    if groups.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (gi, group) in groups.iter().enumerate() {
        if gi > 0 {
            out.push(Line {
                kind: Kind::Sep,
                text: "\u{22ef}".to_string(),
                emphasis: Vec::new(),
            });
        }
        for op in group {
            // Inline (word-level) changes give per-segment `emphasized` flags,
            // which become char ranges within each rendered line.
            for change in diff.iter_inline_changes(op) {
                let kind = match change.tag() {
                    ChangeTag::Delete => Kind::Del,
                    ChangeTag::Insert => Kind::Add,
                    ChangeTag::Equal => Kind::Context,
                };
                // Emphasis ranges are in *chars* (not bytes) of the final
                // `text`, so the renderer can slice by column.
                let mut text = String::new();
                let mut emphasis = Vec::new();
                for (emph, value) in change.iter_strings_lossy() {
                    // Only the trailing newline is trimmed; the renderer owns
                    // the prefix and line breaks.
                    let seg = value.trim_end_matches('\n');
                    let start = text.chars().count();
                    text.push_str(seg);
                    // Context lines never carry emphasis (nothing differs).
                    if emph && kind != Kind::Context {
                        emphasis.push((start, text.chars().count()));
                    }
                }
                out.push(Line {
                    kind,
                    text,
                    emphasis,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Changes far apart are two groups with one separator between them,
    /// none before the first.
    #[test]
    fn far_apart_changes_get_one_separator() {
        let old = (0..20)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let new = old.replace("l1\n", "L1\n").replace("l18\n", "L18\n");
        let lines = build(&old, &new);
        assert_eq!(lines.iter().filter(|l| l.kind == Kind::Sep).count(), 1);
        assert_ne!(lines.first().map(|l| l.kind), Some(Kind::Sep));
    }

    use super::*;

    #[test]
    fn identical_texts_have_no_diff() {
        assert_eq!(build("a\nb\n", "a\nb\n"), [] as [Line; 0]);
    }

    #[test]
    fn marks_added_and_removed_lines() {
        let lines = build("one\ntwo\nthree\n", "one\nTWO\nthree\n");
        assert!(lines.iter().any(|l| l.kind == Kind::Del && l.text == "two"));
        assert!(lines.iter().any(|l| l.kind == Kind::Add && l.text == "TWO"));
        assert!(
            lines
                .iter()
                .any(|l| l.kind == Kind::Context && l.text == "one")
        );
    }

    #[test]
    fn word_level_emphasis_marks_the_changed_span() {
        // Only "quick" → "slow" differs; emphasis should cover that word, not the
        // whole line.
        let lines = build("the quick fox\n", "the slow fox\n");
        let del = lines
            .iter()
            .find(|l| l.kind == Kind::Del)
            .expect("a deleted line");
        assert!(!del.emphasis.is_empty(), "changed line has word emphasis");
        // The emphasized span decodes to the differing word within the line.
        let (s, e) = del.emphasis[0];
        let span: String = del.text.chars().skip(s).take(e - s).collect();
        assert!(
            span.contains("quick"),
            "emphasis covers the changed word: {span:?}"
        );
        assert!(e - s < del.text.chars().count(), "not the whole line");
    }

    #[test]
    fn separates_distant_hunks() {
        let mut newv: Vec<String> = (0..40).map(|i| format!("line {i}\n")).collect();
        let old: String = newv.concat();
        newv[2] = "CHANGED A\n".to_string();
        newv[37] = "CHANGED B\n".to_string();
        let lines = build(&old, &newv.concat());
        assert!(
            lines.iter().any(|l| l.kind == Kind::Sep),
            "distant hunks are separated"
        );
    }
}
