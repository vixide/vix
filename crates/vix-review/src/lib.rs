//! Branch review (T665): turn the unified diff of a revision range into one
//! multi-file buffer, keep line comments against it, and export them.
//!
//! The crate is pure: it parses diff text and renders text. Running `git`
//! lives in `vix-git`, and reading or writing the comment file is the host's
//! job (it goes through the filesystem authority). See `spec/index.md`.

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
#![deny(missing_docs)]

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// Which side of the diff a comment is anchored to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Side {
    /// The old file (a removed line).
    Old,
    /// The new file (an added or unchanged line).
    New,
}

/// One saved line comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Repository-relative path of the file.
    pub file: String,
    /// Side of the diff the line number counts on.
    pub side: Side,
    /// 1-based line number on that side.
    pub line: usize,
    /// The diff line's text when the comment was written, so an export reads
    /// without the diff beside it.
    pub code: String,
    /// The comment itself.
    pub text: String,
}

/// Kind of one hunk line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineKind {
    /// Unchanged context.
    Context,
    /// Added in the new file.
    Added,
    /// Removed from the old file.
    Removed,
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// Context, added or removed.
    pub kind: LineKind,
    /// Text without the leading `+`, `-` or space.
    pub text: String,
    /// 1-based line number in the old file (not for added lines).
    pub old: Option<usize>,
    /// 1-based line number in the new file (not for removed lines).
    pub new: Option<usize>,
    /// Git printed `\ No newline at end of file` right after this line.
    pub no_newline: bool,
}

/// One `@@` hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// The `@@ -a,b +c,d @@ ...` header line.
    pub header: String,
    /// The hunk's lines.
    pub lines: Vec<DiffLine>,
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// Repository-relative path (the new path, or the old one for a deletion).
    pub path: String,
    /// `true` for a binary file, which has no hunks.
    pub binary: bool,
    /// The file's hunks.
    pub hunks: Vec<Hunk>,
}

/// The narrowest terminal width, in columns, at which the two-pane view is
/// drawn; below it the host falls back to the inline buffer.
pub const MIN_SIDE_BY_SIDE_WIDTH: u16 = 60;

/// Columns the line number takes at the start of a pair cell (`"{:>4} "`);
/// the text of a cell gets the cell's width minus this.
pub const GUTTER: usize = 5;

/// Split `text` into pieces of at most `width` display columns, as char
/// ranges `(start, end)` into `text`. Empty text is one empty piece, so a
/// wrapped line is never zero rows tall. A character wider than `width` gets a piece of its own.
#[must_use]
pub fn wrap_text(text: &str, width: usize) -> Vec<(usize, usize)> {
    use unicode_width::UnicodeWidthChar;
    let width = width.max(1);
    let mut out = Vec::new();
    let (mut start, mut used, mut count) = (0usize, 0usize, 0usize);
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        if used > 0 && add_or(used, w, usize::MAX) > width {
            out.push((start, count));
            start = count;
            used = 0;
        }
        used = add_or(used, w, usize::MAX);
        count = add_or(count, 1, usize::MAX);
    }
    out.push((start, count));
    out
}

/// One side of a two-pane row: a numbered line of the old or new file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// 1-based line number on this side.
    pub number: usize,
    /// The line's text, without the diff marker.
    pub text: String,
    /// How the line changed: [`LineKind::Removed`] on the left,
    /// [`LineKind::Added`] on the right, [`LineKind::Context`] on both.
    pub kind: LineKind,
    /// The row of the inline buffer ([`Review::render`]) this line is on,
    /// which is where a click on the cell puts the cursor.
    pub inline: usize,
    /// Char ranges (`start..end`, in chars of `text`) that differ from the line
    /// paired with this one, as `vix_diff_view` finds them word by word. Empty
    /// for an unpaired line, a context line, and a line that differs entirely.
    pub marks: Vec<(usize, usize)>,
}

/// One half of a two-pane row: where a click landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Half {
    /// The old text.
    Left,
    /// The new text.
    Right,
}

/// What a two-pane row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PaneKind {
    /// The title, a file heading, a `(binary file)` note or a hunk header:
    /// one text across the full width.
    Heading,
    /// A saved comment, across the full width.
    Comment,
    /// A line pair: old text on the left, new text on the right. Either side
    /// is `None` when the other has no counterpart (a pure addition or removal).
    Pair {
        /// The old file's line.
        left: Option<Cell>,
        /// The new file's line.
        right: Option<Cell>,
    },
}

/// One row of the two-pane view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneRow {
    /// What the row shows.
    pub kind: PaneKind,
    /// The text of a [`PaneKind::Heading`] or [`PaneKind::Comment`] row; empty for a pair.
    pub text: String,
    /// First row of the inline buffer ([`Review::render`]) this row stands
    /// for. The inline buffer keeps the cursor, so the two-pane view scrolls
    /// and highlights by these.
    pub first: usize,
    /// Last inline row this row stands for (inclusive).
    pub last: usize,
}

/// The review laid out for the two-pane view: old text left, new text right, aligned hunk by hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideBySide {
    /// The rows, top to bottom.
    pub rows: Vec<PaneRow>,
}

impl PaneRow {
    /// How many screen lines this row takes when each pair cell is wrapped
    /// within its pane (`left` and `right` columns wide, as
    /// [`SideBySide::halves`] gives); the longer side decides and the shorter
    /// is padded. Headings and comments stay one line (they are cut).
    #[must_use]
    pub fn height(&self, left: usize, right: usize) -> usize {
        let PaneKind::Pair { left: l, right: r } = &self.kind else {
            return 1;
        };
        let lines = |c: &Option<Cell>, w: usize| {
            c.as_ref()
                .map_or(1, |c| wrap_text(&c.text, sub_or(w, GUTTER, 0)).len())
        };
        lines(l, left).max(lines(r, right))
    }
}

impl SideBySide {
    /// Screen lines of row `index` in a view `width` columns wide: its
    /// wrapped height when `wrap` is on, else 1. A missing row is 1.
    #[must_use]
    pub fn row_height(&self, index: usize, width: usize, wrap: bool) -> usize {
        if !wrap {
            return 1;
        }
        let (l, r) = Self::halves(width);
        self.rows.get(index).map_or(1, |row| row.height(l, r))
    }

    /// The row under screen line `y` of a view that starts at row `first`,
    /// and which line of that row it is (0 for its first line); `None` past
    /// the last row. `row_height` gives each row's screen lines.
    #[must_use]
    pub fn row_at(
        &self,
        first: usize,
        y: usize,
        row_height: impl Fn(usize) -> usize,
    ) -> Option<(usize, usize)> {
        let mut top = 0;
        for index in first..self.rows.len() {
            let h = row_height(index).max(1);
            if y < add_or(top, h, usize::MAX) {
                return Some((index, sub_or(y, top, 0)));
            }
            top = add_or(top, h, usize::MAX);
        }
        None
    }

    /// The largest first row that still fills a view `height` lines tall with
    /// rows to the end (0 when everything fits), for bounding the wheel.
    #[must_use]
    pub fn last_first(&self, height: usize, row_height: impl Fn(usize) -> usize) -> usize {
        let (mut index, mut used) = (self.rows.len(), 0);
        while let Some(previous) = index.checked_sub(1)
            && add_or(used, row_height(previous).max(1), usize::MAX) <= height
        {
            index = previous;
            used = add_or(used, row_height(index).max(1), usize::MAX);
        }
        index.min(sub_or(self.rows.len(), 1, 0))
    }

    /// Index of the first row that covers inline row `inline` or comes after
    /// it; the last row when `inline` is past the end. This is how the two
    /// views stay scroll-synced.
    #[must_use]
    pub fn row_for_inline(&self, inline: usize) -> usize {
        self.rows
            .iter()
            .position(|r| r.last >= inline)
            .unwrap_or_else(|| sub_or(self.rows.len(), 1, 0))
    }

    /// The widths of the left and right panes in a view `width` columns wide:
    /// one column goes to the divider, the right pane takes the odd one.
    #[must_use]
    pub fn halves(width: usize) -> (usize, usize) {
        let usable = sub_or(width, 1, 0);
        let left = usable.div_euclid(2);
        (left, sub_or(usable, left, 0))
    }

    /// The first row to show in a view `height` screen lines tall: the row
    /// for the buffer's top line `top_inline`, moved only as far as needed to
    /// keep the row of `cursor` (an inline row) inside the view. `row_height`
    /// gives the screen lines of a row (see [`Self::row_height`]).
    #[must_use]
    pub fn view_start(
        &self,
        top_inline: usize,
        cursor: usize,
        height: usize,
        row_height: impl Fn(usize) -> usize,
    ) -> usize {
        let mut first = self.row_for_inline(top_inline);
        let selected = self.row_for_inline(cursor);
        if selected < first {
            return selected;
        }
        if height == 0 {
            return first;
        }
        // Screen lines of the rows from `first` down to the cursor's row.
        let mut used: usize = (first..=selected).fold(0, |total, i| {
            add_or(total, row_height(i).max(1), usize::MAX)
        });
        while used > height && first < selected {
            used = sub_or(used, row_height(first).max(1), 0);
            first = add_or(first, 1, usize::MAX);
        }
        first
    }

    /// The inline buffer's top line that makes row `index` the first one
    /// [`Self::row_for_inline`] finds, so that scrolling the two-pane view can
    /// move the inline buffer's offset. Paired rows overlap in inline rows, so
    /// this is one past the largest `last` of the rows above, or that row's
    /// own `last` when that is not possible.
    #[must_use]
    pub fn top_for_row(&self, index: usize) -> usize {
        let Some(row) = self.rows.get(index) else {
            return self.rows.last().map_or(0, |r| r.last);
        };
        let above = self
            .rows
            .get(..index)
            .unwrap_or(&[])
            .iter()
            .map(|r| add_or(r.last, 1, usize::MAX))
            .max();
        above.map_or(0, |a| a.min(row.last))
    }

    /// The inline row a click on `half` of row `index` stands for: that cell's
    /// own line, the other cell's when this one is blank, and the row's first
    /// inline row for a heading or comment. `None` past the last row.
    #[must_use]
    pub fn inline_at(&self, index: usize, half: Half) -> Option<usize> {
        let row = self.rows.get(index)?;
        let PaneKind::Pair { left, right } = &row.kind else {
            return Some(row.first);
        };
        let (want, other) = match half {
            Half::Left => (left, right),
            Half::Right => (right, left),
        };
        Some(
            want.as_ref()
                .or(other.as_ref())
                .map_or(row.first, |c| c.inline),
        )
    }
}

/// What a row of the rendered buffer stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Target {
    /// A title or blank row.
    None,
    /// A file heading.
    File(usize),
    /// A hunk header.
    Hunk(usize, usize),
    /// A diff line that can carry a comment.
    Line {
        /// Index into [`Review::files`].
        file: usize,
        /// Side the number counts on.
        side: Side,
        /// 1-based line number on that side.
        line: usize,
    },
    /// A rendered comment row.
    Comment(usize),
}

/// The rendered multi-file buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// Buffer text.
    pub text: String,
    /// One target per buffer line.
    pub targets: Vec<Target>,
}

impl Rendered {
    /// 0-based buffer lines of every hunk header, in order.
    #[must_use]
    pub fn hunk_rows(&self) -> Vec<usize> {
        self.targets
            .iter()
            .enumerate()
            .filter(|(_, t)| matches!(t, Target::Hunk(..)))
            .map(|(i, _)| i)
            .collect()
    }

    /// The `(file, hunk)` indexes of the hunk that `row` is in: its header
    /// row or any diff or comment row under it. `None` on a title, blank or
    /// file-heading row, and on rows before the first hunk of a file.
    #[must_use]
    pub fn hunk_at(&self, row: usize) -> Option<(usize, usize)> {
        let upto = row.min(self.targets.len().checked_sub(1)?);
        for target in self.targets.get(..=upto)?.iter().rev() {
            match target {
                Target::Hunk(f, h) => return Some((*f, *h)),
                Target::File(_) => return None,
                _ => {}
            }
        }
        None
    }

    /// The first hunk header after `row` (wrapping to the first), if any.
    #[must_use]
    pub fn next_hunk(&self, row: usize) -> Option<usize> {
        let rows = self.hunk_rows();
        rows.iter()
            .copied()
            .find(|&r| r > row)
            .or_else(|| rows.first().copied())
    }

    /// The last hunk header before `row` (wrapping to the last), if any.
    #[must_use]
    pub fn prev_hunk(&self, row: usize) -> Option<usize> {
        let rows = self.hunk_rows();
        rows.iter()
            .rev()
            .copied()
            .find(|&r| r < row)
            .or_else(|| rows.last().copied())
    }
}

/// A review of one revision range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// The range as the user typed it (`main..feature`, a commit, `stash@{0}`).
    pub range: String,
    /// The changed files.
    pub files: Vec<FileDiff>,
    /// The saved comments.
    pub comments: Vec<Comment>,
}

impl Review {
    /// Build a review from the unified diff of `range`.
    #[must_use]
    pub fn new(range: &str, diff: &str) -> Self {
        Self {
            range: range.to_string(),
            files: parse(diff),
            comments: Vec::new(),
        }
    }

    /// Total number of changed lines (added plus removed).
    #[must_use]
    pub fn changed_lines(&self) -> usize {
        self.files
            .iter()
            .flat_map(|f| &f.hunks)
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind != LineKind::Context)
            .count()
    }

    /// Comments on `file` at `side`/`line`, with their indexes, leaving
    /// out the ones `hidden` marks (outdated comments, which are not shown at
    /// a line).
    fn comments_at<'a>(
        &'a self,
        file: &'a str,
        side: Side,
        line: usize,
        hidden: &'a [bool],
    ) -> impl Iterator<Item = (usize, &'a Comment)> {
        self.comments.iter().enumerate().filter(move |(i, c)| {
            c.file == file
                && c.side == side
                && c.line == line
                && !hidden.get(*i).copied().unwrap_or(false)
        })
    }

    /// Set the comment on a diff line: a non-empty `text` replaces any comment
    /// already there, an empty one removes it. Returns `true` when a comment
    /// now exists on the line.
    pub fn set_comment(
        &mut self,
        file: &str,
        side: Side,
        line: usize,
        code: &str,
        text: &str,
    ) -> bool {
        self.comments
            .retain(|c| !(c.file == file && c.side == side && c.line == line));
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        self.comments.push(Comment {
            file: file.to_string(),
            side,
            line,
            code: code.to_string(),
            text: text.to_string(),
        });
        true
    }

    /// The comment text on a diff line, if any (for pre-filling an edit).
    #[must_use]
    pub fn comment_text(&self, file: &str, side: Side, line: usize) -> Option<&str> {
        self.comments
            .iter()
            .find(|c| c.file == file && c.side == side && c.line == line)
            .map(|c| c.text.as_str())
    }

    /// Render the whole review as one buffer, with each comment on a row
    /// right under its line.
    #[must_use]
    pub fn render(&self) -> Rendered {
        self.render_with(&[], &[])
    }

    /// [`Self::render`], leaving out of their lines the comments `hidden`
    /// marks and putting the `extra` rows (text, comment index) right after
    /// the title, each as a [`Target::Comment`].
    fn render_with(&self, hidden: &[bool], extra: &[(String, usize)]) -> Rendered {
        let mut text = String::new();
        let mut targets = Vec::new();
        let mut push = |s: &str, t: Target| {
            text.push_str(s);
            text.push('\n');
            targets.push(t);
        };
        push(
            &format!(
                "Review {}: {} files, {} changed lines, {} comments",
                self.range,
                self.files.len(),
                self.changed_lines(),
                self.comments.len()
            ),
            Target::None,
        );
        for (row, index) in extra {
            push(row, Target::Comment(*index));
        }
        for (fi, f) in self.files.iter().enumerate() {
            push("", Target::None);
            push(&format!("=== {}", f.path), Target::File(fi));
            if f.binary {
                push("(binary file)", Target::None);
            }
            for (hi, h) in f.hunks.iter().enumerate() {
                push(&h.header, Target::Hunk(fi, hi));
                for l in &h.lines {
                    let (mark, side, n) = match l.kind {
                        LineKind::Context => (' ', Side::New, l.new),
                        LineKind::Added => ('+', Side::New, l.new),
                        LineKind::Removed => ('-', Side::Old, l.old),
                    };
                    let n = n.unwrap_or(0);
                    push(
                        &format!("{mark}{}", l.text),
                        Target::Line {
                            file: fi,
                            side,
                            line: n,
                        },
                    );
                    if l.no_newline {
                        push(NO_NEWLINE, Target::None);
                    }
                    for (ci, c) in self.comments_at(&f.path, side, n, hidden) {
                        push(
                            &format!("    >> {}", c.text.replace('\n', " ")),
                            Target::Comment(ci),
                        );
                    }
                }
            }
        }
        Rendered { text, targets }
    }

    /// Lay the review out for the two-pane view (see [`SideBySide`]). Within
    /// a hunk a run of removed lines is paired with the run of added lines
    /// that follows it, line by line; the longer run leaves blank cells on the
    /// other side. Context lines show on both sides. Comments follow the pair
    /// group they belong to. Row counting mirrors [`Self::render`] exactly, so
    /// every row's `first`/`last` indexes the inline buffer.
    #[must_use]
    pub fn side_by_side(&self) -> SideBySide {
        self.side_by_side_with(&[], &[])
    }

    /// [`Self::side_by_side`] for [`Self::render_with`]'s buffer: the
    /// `extra` rows follow the title as comment rows.
    fn side_by_side_with(&self, hidden: &[bool], extra: &[(String, usize)]) -> SideBySide {
        let mut rows: Vec<PaneRow> = Vec::new();
        let mut row = 0usize; // next inline row
        let heading = |rows: &mut Vec<PaneRow>, row: &mut usize, text: String| {
            rows.push(PaneRow {
                kind: PaneKind::Heading,
                text,
                first: *row,
                last: *row,
            });
            *row = add_or(*row, 1, usize::MAX);
        };
        heading(
            &mut rows,
            &mut row,
            format!(
                "Review {}: {} files, {} changed lines, {} comments",
                self.range,
                self.files.len(),
                self.changed_lines(),
                self.comments.len()
            ),
        );
        for (text, _) in extra {
            rows.push(PaneRow {
                kind: PaneKind::Comment,
                text: text.clone(),
                first: row,
                last: row,
            });
            row = add_or(row, 1, usize::MAX);
        }
        for f in &self.files {
            row = add_or(row, 1, usize::MAX); // the blank row before the file heading
            heading(&mut rows, &mut row, format!("=== {}", f.path));
            if f.binary {
                heading(&mut rows, &mut row, "(binary file)".to_string());
            }
            for h in &f.hunks {
                heading(&mut rows, &mut row, h.header.clone());
                self.pane_hunk(f, h, &mut row, &mut rows, hidden);
            }
        }
        SideBySide { rows }
    }

    /// Append the rows of one hunk (see [`Self::side_by_side`]).
    fn pane_hunk(
        &self,
        f: &FileDiff,
        h: &Hunk,
        row: &mut usize,
        rows: &mut Vec<PaneRow>,
        hidden: &[bool],
    ) {
        // A pending change group: removed and added lines with their inline
        // rows, plus the comments that follow them.
        let mut removed: Vec<(Cell, usize)> = Vec::new();
        let mut added: Vec<(Cell, usize)> = Vec::new();
        let mut comments: Vec<(String, usize)> = Vec::new();
        for l in &h.lines {
            let at = *row;
            *row = add_or(*row, add_or(1, usize::from(l.no_newline), 0), usize::MAX);
            let (side, n) = match l.kind {
                LineKind::Removed => (Side::Old, l.old.unwrap_or(0)),
                _ => (Side::New, l.new.unwrap_or(0)),
            };
            let cell = |number: usize| Cell {
                number,
                text: l.text.clone(),
                kind: l.kind,
                inline: at,
                marks: Vec::new(),
            };
            // Inline, a line's comments sit right under it (and its marker).
            let mut here = Vec::new();
            for (_, c) in self.comments_at(&f.path, side, n, hidden) {
                here.push((format!("    >> {}", c.text.replace('\n', " ")), *row));
                *row = add_or(*row, 1, usize::MAX);
            }
            match l.kind {
                LineKind::Removed => {
                    // A removal after additions starts a new group.
                    if !added.is_empty() {
                        flush_group(rows, &mut removed, &mut added, &mut comments);
                    }
                    removed.push((cell(n), at));
                    comments.extend(here);
                }
                LineKind::Added => {
                    added.push((cell(n), at));
                    comments.extend(here);
                }
                LineKind::Context => {
                    flush_group(rows, &mut removed, &mut added, &mut comments);
                    let c = cell(n);
                    rows.push(PaneRow {
                        kind: PaneKind::Pair {
                            left: Some(Cell {
                                number: l.old.unwrap_or(0),
                                ..c.clone()
                            }),
                            right: Some(c),
                        },
                        text: String::new(),
                        first: at,
                        last: add_or(at, usize::from(l.no_newline), usize::MAX),
                    });
                    for (text, r) in here {
                        rows.push(PaneRow {
                            kind: PaneKind::Comment,
                            text,
                            first: r,
                            last: r,
                        });
                    }
                }
            }
        }
        flush_group(rows, &mut removed, &mut added, &mut comments);
    }

    /// A one-hunk unified patch for `git apply`: file headers, the hunk header
    /// and its lines. A hunk that starts at `-0,0` is a new file
    /// (`--- /dev/null`) and one that ends at `+0,0` a deletion
    /// (`+++ /dev/null`). `None` for a binary file or an index out of range.
    /// A `\ No newline at end of file` marker is kept after the line it
    /// follows, so such a hunk applies.
    #[must_use]
    pub fn hunk_patch(&self, file: usize, hunk: usize) -> Option<String> {
        let f = self.files.get(file)?;
        if f.binary {
            return None;
        }
        let h = f.hunks.get(hunk)?;
        let mut out = patch_header(&f.path, h);
        push_hunk(&mut out, h);
        Some(out)
    }

    /// One patch holding every hunk of every text file (binary files and
    /// files without hunks are skipped), for staging a whole stash or range
    /// at once. `None` when there is nothing to apply.
    #[must_use]
    pub fn full_patch(&self) -> Option<String> {
        let mut out = String::new();
        for f in self.files.iter().filter(|f| !f.binary) {
            let Some(first) = f.hunks.first() else {
                continue;
            };
            out.push_str(&patch_header(&f.path, first));
            for h in &f.hunks {
                push_hunk(&mut out, h);
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// How many hunks and files [`Self::full_patch`] covers: `(hunks, files)`
    /// over the text files that have at least one hunk. The discard-all
    /// confirmation names these.
    #[must_use]
    pub fn patch_counts(&self) -> (usize, usize) {
        self.files
            .iter()
            .filter(|f| !f.binary && !f.hunks.is_empty())
            .fold((0, 0), |(h, n), f| {
                (
                    add_or(h, f.hunks.len(), usize::MAX),
                    add_or(n, 1, usize::MAX),
                )
            })
    }

    /// Replace the diff with a freshly computed one for the same range
    /// (after a stage or discard), keeping every comment. Comments whose line
    /// is gone stay stored but are not shown.
    pub fn replace_diff(&mut self, diff: &str) {
        self.files = parse(diff);
    }

    /// The code text of a [`Target::Line`], for storing with a comment.
    #[must_use]
    pub fn line_text(&self, file: usize, side: Side, line: usize) -> Option<&str> {
        self.files
            .get(file)?
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .find(|l| match side {
                Side::New => l.new == Some(line) && l.kind != LineKind::Removed,
                Side::Old => l.old == Some(line) && l.kind == LineKind::Removed,
            })
            .map(|l| l.text.as_str())
    }

    /// The comments as Markdown, grouped by file, ready to paste into a pull
    /// request or an agent prompt.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = format!("# Review of `{}`\n", self.range);
        if self.comments.is_empty() {
            out.push_str("\nNo comments.\n");
            return out;
        }
        let mut sorted: Vec<&Comment> = self.comments.iter().collect();
        sorted.sort_by(|a, b| (&a.file, a.line, a.side).cmp(&(&b.file, b.line, b.side)));
        let mut current = "";
        for c in sorted {
            if c.file != current {
                let _ = write!(out, "\n## `{}`\n", c.file);
                current = &c.file;
            }
            let side = match c.side {
                Side::Old => " (old)",
                Side::New => "",
            };
            let _ = write!(out, "\n- **Line {}{side}**: {}\n", c.line, c.text);
            if !c.code.trim().is_empty() {
                let _ = write!(out, "  ```\n  {}\n  ```\n", c.code);
            }
        }
        out
    }

    /// The comments as JSON (`{"range": .., "comments": [..]}`).
    #[must_use]
    pub fn to_json(&self) -> String {
        // The on-disk shape of an exported review: a private DTO so the JSON
        // format stays decoupled from `Review`'s in-memory fields.
        #[derive(Serialize)]
        struct Out<'a> {
            range: &'a str,
            comments: &'a [Comment],
        }
        // These plain strings always serialize; were it ever not, there is no text.
        let Ok(json) = serde_json::to_string_pretty(&Out {
            range: &self.range,
            comments: &self.comments,
        }) else {
            return String::new();
        };
        json
    }

    /// Load comments saved by [`Review::to_json`] into this review. Text that
    /// does not parse leaves the review unchanged and returns `false`.
    pub fn load_json(&mut self, json: &str) -> bool {
        // Mirror of `Out`; `default` makes a file with no `comments` key load as
        // an empty review instead of failing.
        #[derive(Deserialize)]
        struct In {
            #[serde(default)]
            range: Option<String>,
            #[serde(default)]
            comments: Vec<Comment>,
        }
        match serde_json::from_str::<In>(json) {
            // Comments saved for a different range must never load here.
            Ok(v) if v.range.as_deref().is_some_and(|r| r != self.range) => false,
            Ok(v) => {
                self.comments = v.comments;
                true
            }
            Err(_) => false,
        }
    }
}

/// How many diff lines a comment's excerpt keeps: the commented line and the
/// hunk lines right above it ([`Anchor::excerpt`]).
pub const EXCERPT_LINES: usize = 3;

/// What ties one comment of a [`BoundReview`] to the revision it was written
/// against (T820).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Anchor {
    /// The reviewed revision when the comment was written (what
    /// `git rev-parse` says the range is); `None` for a comment saved before
    /// revisions were recorded, or when the range did not resolve.
    pub revision: Option<String>,
    /// Up to [`EXCERPT_LINES`] diff lines ending with the commented one, each
    /// with its `+`, `-` or space marker, so the comment keeps its context
    /// after the diff has moved on. Empty for an older comment.
    pub excerpt: Vec<String>,
    /// The comment's line could not be found, or not unambiguously, in the
    /// diff now shown. It is kept, listed under the title and exported, but
    /// not shown at a line.
    pub outdated: bool,
    /// Outdated, and nothing it quoted is left (T1055): its file is gone from
    /// the diff, or no line there holds its code or its excerpt. Listed and
    /// exported as orphaned rather than outdated.
    pub orphaned: bool,
}

/// A [`Review`] bound to the revision it shows (T820): every comment records
/// the revision it was written against and a short excerpt of the diff
/// around it, and when the review is reopened or re-diffed on another
/// revision each comment is placed again by its code and excerpt, or marked
/// outdated when its place is gone or ambiguous.
///
/// It reads as its [`Review`] (`Deref`); comments change only through its
/// own methods, which keep each comment's [`Anchor`] beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundReview {
    /// The range, its diff and its comments.
    review: Review,
    /// The revision the diff was taken from.
    revision: Option<String>,
    /// One anchor per comment, in the same order.
    anchors: Vec<Anchor>,
}

impl std::ops::Deref for BoundReview {
    type Target = Review;

    fn deref(&self) -> &Review {
        &self.review
    }
}

/// One comment as a bound review stores it: the [`Comment`] fields plus its
/// anchor. A [`Review::load_json`] ignores the extra fields.
#[derive(Serialize)]
struct StoredOut<'a> {
    #[serde(flatten)]
    comment: &'a Comment,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<&'a str>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    excerpt: &'a [String],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    outdated: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    orphaned: bool,
}

/// [`StoredOut`] read back; every anchor field is optional, so an older file
/// (plain [`Comment`]s) loads.
#[derive(Deserialize)]
struct StoredIn {
    #[serde(flatten)]
    comment: Comment,
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    excerpt: Vec<String>,
    #[serde(default)]
    outdated: bool,
    #[serde(default)]
    orphaned: bool,
}

/// The line number `l` has on `side`, when it is a line of that side (a
/// removed line is on the old side, every other line on the new one).
fn on_side(l: &DiffLine, side: Side) -> Option<usize> {
    match side {
        Side::New if l.kind != LineKind::Removed => l.new,
        Side::Old if l.kind == LineKind::Removed => l.old,
        _ => None,
    }
}

/// A diff line as the buffer shows it: its marker, then its text.
fn marked(l: &DiffLine) -> String {
    let mark = match l.kind {
        LineKind::Context => ' ',
        LineKind::Added => '+',
        LineKind::Removed => '-',
    };
    format!("{mark}{}", l.text)
}

impl BoundReview {
    /// A review of `range` from its unified `diff`, taken at `revision`
    /// (`None` when the range could not be resolved).
    #[must_use]
    pub fn new(range: &str, diff: &str, revision: Option<&str>) -> Self {
        Self {
            review: Review::new(range, diff),
            revision: revision.map(str::to_string),
            anchors: Vec::new(),
        }
    }

    /// The plain review.
    #[must_use]
    pub fn review(&self) -> &Review {
        &self.review
    }

    /// The revision the diff was taken from.
    #[must_use]
    pub fn revision(&self) -> Option<&str> {
        self.revision.as_deref()
    }

    /// The anchor of comment `index`.
    #[must_use]
    pub fn anchor(&self, index: usize) -> Option<&Anchor> {
        self.anchors.get(index)
    }

    /// How many comments are outdated.
    #[must_use]
    pub fn outdated_count(&self) -> usize {
        self.anchors.iter().filter(|a| a.outdated).count()
    }

    /// One anchor per comment, whatever happened before.
    fn pad(&mut self) {
        self.anchors
            .resize_with(self.review.comments.len(), Anchor::default);
    }

    /// Which comments are outdated, by index.
    fn hidden(&self) -> Vec<bool> {
        self.anchors.iter().map(|a| a.outdated).collect()
    }

    /// The excerpt of the diff line `side`/`line` of `file`: up to
    /// [`EXCERPT_LINES`] lines of its hunk ending with it.
    fn excerpt(&self, file: &str, side: Side, line: usize) -> Vec<String> {
        let Some(f) = self.review.files.iter().find(|f| f.path == file) else {
            return Vec::new();
        };
        for h in &f.hunks {
            if let Some(k) = h.lines.iter().position(|l| on_side(l, side) == Some(line)) {
                let start = sub_or(k, sub_or(EXCERPT_LINES, 1, 0), 0);
                return h
                    .lines
                    .get(start..=k)
                    .unwrap_or(&[])
                    .iter()
                    .map(marked)
                    .collect();
            }
        }
        Vec::new()
    }

    /// Set the comment on a diff line, as [`Review::set_comment`] does, taking
    /// the line's code and excerpt from the diff and binding it to this
    /// review's revision. An outdated comment that happens to name the same
    /// line is left alone. Returns `true` when a comment now exists there.
    pub fn set_comment(&mut self, file: &str, side: Side, line: usize, text: &str) -> bool {
        self.pad();
        let keep: Vec<bool> = self
            .review
            .comments
            .iter()
            .zip(&self.anchors)
            .map(|(c, a)| a.outdated || !(c.file == file && c.side == side && c.line == line))
            .collect();
        let mut flags = keep.iter();
        self.review
            .comments
            .retain(|_| flags.next().copied().unwrap_or(true));
        let mut flags = keep.iter();
        self.anchors
            .retain(|_| flags.next().copied().unwrap_or(true));
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let code = self
            .review
            .files
            .iter()
            .position(|f| f.path == file)
            .and_then(|fi| self.review.line_text(fi, side, line))
            .unwrap_or_default()
            .to_string();
        let excerpt = self.excerpt(file, side, line);
        self.review.comments.push(Comment {
            file: file.to_string(),
            side,
            line,
            code,
            text: text.to_string(),
        });
        self.anchors.push(Anchor {
            revision: self.revision.clone(),
            excerpt,
            outdated: false,
            orphaned: false,
        });
        true
    }

    /// Change the text of comment `index` (current or outdated); empty text
    /// removes it. Returns `true` when the comment still exists.
    pub fn edit_comment(&mut self, index: usize, text: &str) -> bool {
        self.pad();
        if index >= self.review.comments.len() {
            return false;
        }
        let text = text.trim();
        if text.is_empty() {
            self.review.comments.remove(index);
            if index < self.anchors.len() {
                self.anchors.remove(index);
            }
            return false;
        }
        if let Some(c) = self.review.comments.get_mut(index) {
            c.text = text.to_string();
        }
        true
    }

    /// The text of the current (not outdated) comment on a diff line, for
    /// pre-filling an edit.
    #[must_use]
    pub fn comment_text(&self, file: &str, side: Side, line: usize) -> Option<&str> {
        self.review
            .comments
            .iter()
            .enumerate()
            .find(|(i, c)| {
                c.file == file
                    && c.side == side
                    && c.line == line
                    && !self.anchors.get(*i).is_some_and(|a| a.outdated)
            })
            .map(|(_, c)| c.text.as_str())
    }

    /// Replace the diff with a fresh one of the same range, now at
    /// `revision`, and place every comment again.
    pub fn replace_diff(&mut self, diff: &str, revision: Option<&str>) {
        self.review.replace_diff(diff);
        self.revision = revision.map(str::to_string);
        self.reanchor();
    }

    /// Place every comment in the diff now shown. A comment written at this
    /// very revision whose line still holds its code stays where it is.
    /// Otherwise it goes to the one line of its file and side that holds its
    /// code; when several do, to the one of them with the excerpt's lines
    /// right above it (as far as the hunk reaches). With no such line, or more
    /// than one, it is outdated and keeps its old line number.
    fn reanchor(&mut self) {
        self.pad();
        let places: Vec<(Option<usize>, bool)> = self
            .review
            .comments
            .iter()
            .zip(&self.anchors)
            .map(|(c, a)| (self.place(c, a), self.gone(c, a)))
            .collect();
        for ((c, a), place) in self
            .review
            .comments
            .iter_mut()
            .zip(self.anchors.iter_mut())
            .zip(places)
        {
            match place {
                (Some(line), _) => {
                    c.line = line;
                    (a.outdated, a.orphaned) = (false, false);
                }
                (None, gone) => (a.outdated, a.orphaned) = (true, gone),
            }
        }
    }

    /// Where comment `c` belongs in the diff now shown (see
    /// [`Self::reanchor`]).
    fn place(&self, c: &Comment, a: &Anchor) -> Option<usize> {
        let f = self.review.files.iter().find(|f| f.path == c.file)?;
        let here = f
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .find(|l| on_side(l, c.side) == Some(c.line));
        if a.revision == self.revision && here.is_some_and(|l| l.text == c.code) {
            return Some(c.line);
        }
        // The excerpt's lines above the commented one, nearest last.
        let above: Vec<&str> = a
            .excerpt
            .split_last()
            .map_or(&[][..], |(_, rest)| rest)
            .iter()
            .map(|s| s.get(1..).unwrap_or(""))
            .collect();
        // Every line holding the code, and whether the excerpt's lines sit
        // right above it.
        let found: Vec<(usize, bool)> = f
            .hunks
            .iter()
            .flat_map(|h| {
                h.lines.iter().enumerate().filter_map(|(k, l)| {
                    let n = on_side(l, c.side)?;
                    if l.text != c.code {
                        return None;
                    }
                    let prev = h.lines.get(..k).unwrap_or(&[]);
                    let fits = prev
                        .iter()
                        .rev()
                        .zip(above.iter().rev())
                        .all(|(p, want)| p.text == *want);
                    Some((n, fits))
                })
            })
            .collect();
        let only = |list: Vec<usize>| match list.as_slice() {
            [one] => Some(*one),
            _ => None,
        };
        only(found.iter().map(|(n, _)| *n).collect()).or_else(|| {
            only(
                found
                    .iter()
                    .filter(|(_, fits)| *fits)
                    .map(|(n, _)| *n)
                    .collect(),
            )
        })
    }

    /// Whether nothing comment `c` quoted is left in the diff now shown: its
    /// file is gone, or no line of it (either side) holds its code or a line
    /// of its excerpt (T1055).
    fn gone(&self, c: &Comment, a: &Anchor) -> bool {
        let Some(f) = self.review.files.iter().find(|f| f.path == c.file) else {
            return true;
        };
        let wanted: Vec<&str> = (a.excerpt.iter().map(|s| s.get(1..).unwrap_or("")))
            .chain([c.code.as_str()])
            .filter(|s| !s.trim().is_empty())
            .collect();
        !f.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .any(|l| wanted.contains(&l.text.as_str()))
    }

    /// The rows shown under the title for the outdated comments: each
    /// comment, then its excerpt (or its code), as (text, comment index).
    fn outdated_rows(&self) -> Vec<(String, usize)> {
        let mut rows = Vec::new();
        for (i, (c, a)) in self.review.comments.iter().zip(&self.anchors).enumerate() {
            if !a.outdated {
                continue;
            }
            let old = if c.side == Side::Old { " (old)" } else { "" };
            let status = if a.orphaned { "orphaned" } else { "outdated" };
            rows.push((
                format!(
                    "    >> ({status}) {}:{}{old}: {}",
                    c.file,
                    c.line,
                    c.text.replace('\n', " ")
                ),
                i,
            ));
            if a.excerpt.is_empty() {
                if !c.code.trim().is_empty() {
                    rows.push((format!("       | {}", c.code), i));
                }
            } else {
                for l in &a.excerpt {
                    rows.push((format!("       | {l}"), i));
                }
            }
        }
        rows
    }

    /// Render the review as [`Review::render`] does, with outdated comments
    /// listed (with their excerpts) right under the title instead of at a
    /// line.
    #[must_use]
    pub fn render(&self) -> Rendered {
        self.review
            .render_with(&self.hidden(), &self.outdated_rows())
    }

    /// The two-pane layout of [`Self::render`]'s buffer.
    #[must_use]
    pub fn side_by_side(&self) -> SideBySide {
        self.review
            .side_by_side_with(&self.hidden(), &self.outdated_rows())
    }

    /// The comments as JSON: [`Review::to_json`]'s shape plus the review's
    /// `revision` and, per comment, its `revision`, `excerpt` and
    /// `outdated` flag.
    #[must_use]
    pub fn to_json(&self) -> String {
        #[derive(Serialize)]
        struct Out<'a> {
            range: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            revision: Option<&'a str>,
            comments: Vec<StoredOut<'a>>,
        }
        let comments = self
            .review
            .comments
            .iter()
            .enumerate()
            .map(|(i, comment)| {
                let a = self.anchors.get(i);
                StoredOut {
                    comment,
                    revision: a.and_then(|a| a.revision.as_deref()),
                    excerpt: a.map_or(&[][..], |a| a.excerpt.as_slice()),
                    outdated: a.is_some_and(|a| a.outdated),
                    orphaned: a.is_some_and(|a| a.orphaned),
                }
            })
            .collect();
        // Plain strings always serialize; were it ever not, there is no text.
        serde_json::to_string_pretty(&Out {
            range: &self.review.range,
            revision: self.revision.as_deref(),
            comments,
        })
        .unwrap_or_default()
    }

    /// Load comments saved by [`Self::to_json`] (or by [`Review::to_json`])
    /// and place them in this diff. A file saved for another range, or text
    /// that does not parse, leaves the review unchanged and returns `false`.
    pub fn load_json(&mut self, json: &str) -> bool {
        #[derive(Deserialize)]
        struct In {
            #[serde(default)]
            range: Option<String>,
            #[serde(default)]
            comments: Vec<StoredIn>,
        }
        match serde_json::from_str::<In>(json) {
            Ok(v) if v.range.as_deref().is_some_and(|r| r != self.review.range) => false,
            Ok(v) => {
                let (comments, anchors) = v
                    .comments
                    .into_iter()
                    .map(|s| {
                        (
                            s.comment,
                            Anchor {
                                revision: s.revision,
                                excerpt: s.excerpt,
                                outdated: s.outdated,
                                orphaned: s.orphaned,
                            },
                        )
                    })
                    .unzip();
                self.review.comments = comments;
                self.anchors = anchors;
                self.reanchor();
                true
            }
            Err(_) => false,
        }
    }

    /// The comments as Markdown, as [`Review::to_markdown`] lays them out,
    /// with the review's revision under the title, each comment's excerpt as
    /// a `diff` block, and an outdated comment marked as such with the
    /// revision it was written against.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = format!("# Review of `{}`\n", self.review.range);
        if let Some(rev) = &self.revision {
            let _ = write!(out, "\nRevision: `{rev}`\n");
        }
        if self.review.comments.is_empty() {
            out.push_str("\nNo comments.\n");
            return out;
        }
        let none = Anchor::default();
        let mut sorted: Vec<(&Comment, &Anchor)> = self
            .review
            .comments
            .iter()
            .enumerate()
            .map(|(i, c)| (c, self.anchors.get(i).unwrap_or(&none)))
            .collect();
        sorted.sort_by(|(a, _), (b, _)| (&a.file, a.line, a.side).cmp(&(&b.file, b.line, b.side)));
        let mut current = "";
        for (c, a) in sorted {
            if c.file != current {
                let _ = write!(out, "\n## `{}`\n", c.file);
                current = &c.file;
            }
            let side = match c.side {
                Side::Old => " (old)",
                Side::New => "",
            };
            let status = if a.orphaned { "orphaned" } else { "outdated" };
            let state = match (a.outdated, &a.revision) {
                (true, Some(rev)) => format!(", {status}, written on `{rev}`"),
                (true, None) => format!(", {status}"),
                (false, _) => String::new(),
            };
            let _ = write!(out, "\n- **Line {}{side}{state}**: {}\n", c.line, c.text);
            if !a.excerpt.is_empty() {
                out.push_str("  ```diff\n");
                for l in &a.excerpt {
                    let _ = writeln!(out, "  {l}");
                }
                out.push_str("  ```\n");
            } else if !c.code.trim().is_empty() {
                let _ = write!(out, "  ```\n  {}\n  ```\n", c.code);
            }
        }
        out
    }
}

/// Emit the pending change group as aligned rows (removed lines paired with
/// added ones), then its comments, and clear it.
fn flush_group(
    rows: &mut Vec<PaneRow>,
    removed: &mut Vec<(Cell, usize)>,
    added: &mut Vec<(Cell, usize)>,
    comments: &mut Vec<(String, usize)>,
) {
    let (mut rem, mut add) = (std::mem::take(removed), std::mem::take(added));
    for (l, r) in rem.iter_mut().zip(add.iter_mut()) {
        let (a, b) = word_marks(&l.0.text, &r.0.text);
        l.0.marks = a;
        r.0.marks = b;
    }
    for i in 0..rem.len().max(add.len()) {
        let (l, r) = (rem.get(i), add.get(i));
        let at: Vec<usize> = [l, r].into_iter().flatten().map(|(_, at)| *at).collect();
        rows.push(PaneRow {
            kind: PaneKind::Pair {
                left: l.map(|(c, _)| c.clone()),
                right: r.map(|(c, _)| c.clone()),
            },
            text: String::new(),
            first: at.iter().copied().min().unwrap_or(0),
            last: at.iter().copied().max().unwrap_or(0),
        });
    }
    for (text, r) in std::mem::take(comments) {
        rows.push(PaneRow {
            kind: PaneKind::Comment,
            text,
            first: r,
            last: r,
        });
    }
}

/// Char ranges `(start, end)` of a line's changed words.
type Marks = Vec<(usize, usize)>;

/// The char ranges of `old` and `new` that differ word by word, from
/// `vix_diff_view::build` on the two lines. A side that differs from end to
/// end gets none: marking every character says nothing.
fn word_marks(old: &str, new: &str) -> (Marks, Marks) {
    use vix_diff_view::Kind;
    let lines = vix_diff_view::build(&format!("{old}\n"), &format!("{new}\n"));
    let pick = |kind: Kind, text: &str| -> Vec<(usize, usize)> {
        let len = text.chars().count();
        let marks = lines
            .iter()
            .find(|l| l.kind == kind)
            .map_or_default(|l| l.emphasis.clone());
        if marks.iter().any(|&(a, b)| a == 0 && b >= len) {
            Vec::new()
        } else {
            marks
        }
    };
    (pick(Kind::Del, old), pick(Kind::Add, new))
}

/// The file name (without extension) a range's comments are stored under in
/// `.vix/review/`: the readable [`legacy_store_name`] plus a hash of the exact
/// range, so `main..feature/api` and `main..feature_api` never share a file.
#[must_use]
pub fn store_name(range: &str) -> String {
    // FNV-1a, 64-bit: stable across runs and platforms (unlike `DefaultHasher`).
    let hash = range.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{}-{hash:016x}", legacy_store_name(range))
}

/// The pre-hash storage name (lossy: distinct ranges can collide). Kept so an
/// older review file can still be found; [`Review::load_json`] checks its
/// stored range before accepting it.
///
/// Every character other than a letter, digit, `.`, `-` or `_` becomes `_`, and
/// leading dots are dropped so the name never hides.
#[must_use]
pub fn legacy_store_name(range: &str) -> String {
    let s: String = range
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_start_matches('.');
    if s.is_empty() {
        "review".to_string()
    } else {
        s.to_string()
    }
}

/// Which way a reduced patch is going to be applied: staging applies it to the
/// index as written, discarding applies it reversed to the working tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineMode {
    /// `git apply --cached`: unselected removed lines stay (as context),
    /// unselected added lines are left out.
    Stage,
    /// `git apply --reverse`: unselected added lines stay (as context),
    /// unselected removed lines are left out.
    Discard,
}

/// Why a set of rows cannot become a line-level patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelectError {
    /// No added or removed line is in the selected rows.
    NoLines,
    /// The selected lines are in more than one hunk (or file).
    SpansHunks,
    /// The file is binary, or the hunk is gone.
    NoHunk,
    /// Leaving a line out would change whether the file's last line ends in a
    /// newline, which a reduced patch cannot express; select the removed and
    /// the added copy of that line together.
    NoNewline,
}

/// The changed lines picked out of one hunk for a line-level stage or discard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSelection {
    /// Index into [`Review::files`].
    pub file: usize,
    /// Index into the file's hunks.
    pub hunk: usize,
    /// Indexes into the hunk's lines of the added and removed lines picked.
    pub lines: Vec<usize>,
}

impl Review {
    /// The added and removed lines on buffer rows `first..=last` of `rendered`
    /// (context lines, headings and comments in the range are ignored).
    ///
    /// # Errors
    /// [`SelectError::NoLines`] when the rows hold no changed line and
    /// [`SelectError::SpansHunks`] when they hold lines of two hunks.
    pub fn select_rows(
        &self,
        rendered: &Rendered,
        first: usize,
        last: usize,
    ) -> Result<LineSelection, SelectError> {
        let mut found: Option<LineSelection> = None;
        for row in first..=last.min(sub_or(rendered.targets.len(), 1, 0)) {
            let Some(Target::Line { file, side, line }) = rendered.targets.get(row) else {
                continue;
            };
            let Some((f, h)) = rendered.hunk_at(row) else {
                continue;
            };
            if f != *file {
                continue;
            }
            let Some((index, kind)) = self
                .files
                .get(f)
                .and_then(|file| file.hunks.get(h))
                .and_then(|hunk| {
                    let index = hunk.lines.iter().position(|l| match side {
                        Side::Old => l.kind == LineKind::Removed && l.old == Some(*line),
                        Side::New => l.kind != LineKind::Removed && l.new == Some(*line),
                    })?;
                    Some((index, hunk.lines.get(index)?.kind))
                })
            else {
                continue;
            };
            if kind == LineKind::Context {
                continue;
            }
            match &mut found {
                None => {
                    found = Some(LineSelection {
                        file: f,
                        hunk: h,
                        lines: vec![index],
                    });
                }
                Some(sel) if sel.file == f && sel.hunk == h => sel.lines.push(index),
                Some(_) => return Err(SelectError::SpansHunks),
            }
        }
        found.ok_or(SelectError::NoLines)
    }

    /// A one-hunk patch holding only the lines of `sel`, built the way
    /// `git add -p` edits a hunk, for `git apply --cached` ([`LineMode::Stage`])
    /// or `git apply --reverse` ([`LineMode::Discard`]). The hunk header's
    /// counts are recomputed; a `\ No newline at end of file` marker goes with
    /// its line.
    ///
    /// # Errors
    /// [`SelectError::NoHunk`] for a binary file or a missing hunk and
    /// [`SelectError::NoNewline`] when an unselected line that carries the
    /// marker would have to become context.
    pub fn lines_patch(&self, sel: &LineSelection, mode: LineMode) -> Result<String, SelectError> {
        let f = self.files.get(sel.file).ok_or(SelectError::NoHunk)?;
        let h = f
            .hunks
            .get(sel.hunk)
            .filter(|_| !f.binary)
            .ok_or(SelectError::NoHunk)?;
        let mut lines: Vec<DiffLine> = Vec::new();
        let (mut old_count, mut new_count) = (0usize, 0usize);
        for (i, l) in h.lines.iter().enumerate() {
            let picked = sel.lines.contains(&i);
            // The kind this line has in the reduced patch, or dropped.
            let kind = match (l.kind, picked, mode) {
                (LineKind::Context, _, _)
                | (LineKind::Removed, false, LineMode::Stage)
                | (LineKind::Added, false, LineMode::Discard) => LineKind::Context,
                (LineKind::Added, false, LineMode::Stage)
                | (LineKind::Removed, false, LineMode::Discard) => continue,
                (kind, true, _) => kind,
            };
            if kind == LineKind::Context && l.kind != LineKind::Context && l.no_newline {
                return Err(SelectError::NoNewline);
            }
            match kind {
                LineKind::Context => {
                    old_count = add_or(old_count, 1, usize::MAX);
                    new_count = add_or(new_count, 1, usize::MAX);
                }
                LineKind::Removed => old_count = add_or(old_count, 1, usize::MAX),
                LineKind::Added => new_count = add_or(new_count, 1, usize::MAX),
            }
            lines.push(DiffLine { kind, ..l.clone() });
        }
        let header = reduced_header(&h.header, mode, old_count, new_count)?;
        let reduced = Hunk { header, lines };
        let mut out = patch_header(&f.path, &reduced);
        push_hunk(&mut out, &reduced);
        Ok(out)
    }
}

/// The `@@` line for a reduced hunk: the original's function-context suffix,
/// the new counts, and the start of the side the patch is matched against
/// (the old side to stage, the new side to discard) kept; the other start is
/// derived from it, following git's convention for an empty side (the line
/// before the change, or 0 for a whole file).
fn reduced_header(
    original: &str,
    mode: LineMode,
    old_count: usize,
    new_count: usize,
) -> Result<String, SelectError> {
    let words: Vec<&str> = original.split_whitespace().collect();
    // A header with no readable `-start` and `+start` is no hunk to rebuild.
    let start = |w: Option<&&str>, sign: char| -> Option<usize> {
        w?.strip_prefix(sign)?.split(',').next()?.parse().ok()
    };
    let (Some(old_start), Some(new_start)) = (start(words.get(1), '-'), start(words.get(2), '+'))
    else {
        return Err(SelectError::NoHunk);
    };
    let (base, base_count, other_count) = match mode {
        LineMode::Stage => (old_start, old_count, new_count),
        LineMode::Discard => (new_start, new_count, old_count),
    };
    let other = if other_count == 0 {
        sub_or(base, 1, 0)
    } else if base_count == 0 {
        add_or(base, 1, usize::MAX)
    } else {
        base
    };
    let (o, n) = match mode {
        LineMode::Stage => (base, other),
        LineMode::Discard => (other, base),
    };
    let suffix = original.match_indices("@@").nth(1).map_or("", |(i, _)| {
        original.get(add_or(i, 2, usize::MAX)..).unwrap_or("")
    });
    Ok(format!("@@ -{o},{old_count} +{n},{new_count} @@{suffix}"))
}

/// The marker git prints after a line that has no trailing newline.
const NO_NEWLINE: &str = "\\ No newline at end of file";

/// The `---`/`+++` file header for a patch whose first hunk is `h`.
fn patch_header(path: &str, h: &Hunk) -> String {
    let words: Vec<&str> = h.header.split_whitespace().collect();
    let is_new = words.get(1).is_some_and(|w| w.starts_with("-0,0"));
    let is_gone = words.get(2).is_some_and(|w| w.starts_with("+0,0"));
    let old = if is_new {
        "/dev/null".to_string()
    } else {
        format!("a/{path}")
    };
    let new = if is_gone {
        "/dev/null".to_string()
    } else {
        format!("b/{path}")
    };
    format!("--- {old}\n+++ {new}\n")
}

/// Append hunk `h` (header, lines, no-newline markers) to a patch.
fn push_hunk(out: &mut String, h: &Hunk) {
    out.push_str(&h.header);
    out.push('\n');
    for l in &h.lines {
        out.push(match l.kind {
            LineKind::Context => ' ',
            LineKind::Added => '+',
            LineKind::Removed => '-',
        });
        out.push_str(&l.text);
        out.push('\n');
        if l.no_newline {
            out.push_str(NO_NEWLINE);
            out.push('\n');
        }
    }
}

/// Parse a unified diff (`git diff` output) into files and hunks.
#[must_use]
pub fn parse(diff: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let (mut old_n, mut new_n) = (0usize, 0usize);
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.rsplit_once(" b/").map_or(rest, |(_, p)| p).to_string();
            files.push(FileDiff {
                path,
                binary: false,
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with("@@") {
            (old_n, new_n) = parse_hunk_header(line);
            file.hunks.push(Hunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
        } else if let Some(hunk) = file.hunks.last_mut() {
            let (kind, text) = match line.split_at_checked(1) {
                Some(("+", t)) => (LineKind::Added, t),
                Some(("-", t)) => (LineKind::Removed, t),
                Some((" ", t)) => (LineKind::Context, t),
                // "\ No newline at end of file" marks the line before it.
                Some(("\\", _)) => {
                    if let Some(last) = hunk.lines.last_mut() {
                        last.no_newline = true;
                    }
                    continue;
                }
                _ => continue,
            };
            let (old, new) = match kind {
                LineKind::Context => (Some(old_n), Some(new_n)),
                LineKind::Added => (None, Some(new_n)),
                LineKind::Removed => (Some(old_n), None),
            };
            if old.is_some() {
                old_n = add_or(old_n, 1, usize::MAX);
            }
            if new.is_some() {
                new_n = add_or(new_n, 1, usize::MAX);
            }
            hunk.lines.push(DiffLine {
                kind,
                text: text.to_string(),
                old,
                new,
                no_newline: false,
            });
        } else if line.starts_with("Binary files") || line.starts_with("GIT binary patch") {
            file.binary = true;
        }
    }
    files
}

/// `(old start, new start)` from an `@@ -a,b +c,d @@` header (1 when absent).
fn parse_hunk_header(h: &str) -> (usize, usize) {
    let num = |marker: char| {
        h.split_whitespace()
            .find_map(|w| w.strip_prefix(marker))
            .and_then(|w| w.split(',').next())
            .and_then(|w| w.parse().ok())
            .unwrap_or(1)
    };
    (num('-'), num('+'))
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod status_tests;

#[cfg(test)]
#[path = "mutation_tests.rs"]
mod mutation_tests;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
