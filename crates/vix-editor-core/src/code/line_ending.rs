//! The buffer's line breaks (T1123): which ending new breaks get, whether
//! both occur, and the positions of a `\r\n`, which the cursor treats as one.
//! Existing bytes are never changed here; only text on its way in is.

use std::borrow::Cow;

use super::{Code, add_or, sub_or};

/// A line break as text: what ends a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineEnding {
    /// `\n`.
    Lf,
    /// `\r\n`.
    CrLf,
    /// A lone `\r` (classic Mac OS).
    Cr,
}

impl LineEnding {
    /// The characters of this break.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    /// The ending whose characters are `text`, if it is one.
    #[must_use]
    pub fn from_break(text: &str) -> Option<Self> {
        [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr]
            .into_iter()
            .find(|e| e.as_str() == text)
    }
}

/// `text` with each lone `\r` read as a line break, as a terminal's paste
/// writes one; the breaks come out all CRLF when `text` had a CRLF, else LF.
pub(crate) fn lone_cr_as_breaks(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let lf = text.replace("\r\n", "\n").replace('\r', "\n");
    if text.contains("\r\n") {
        Cow::Owned(lf.replace('\n', "\r\n"))
    } else {
        Cow::Owned(lf)
    }
}

/// How many `\r\n` and how many bare `\n` a stretch of text holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Breaks {
    crlf: usize,
    lf: usize,
}

impl Code {
    /// The breaks whose `\n` is in the char range `from..to`.
    fn breaks_in(&self, from: usize, to: usize) -> Breaks {
        let len = self.content.len_chars();
        let from = from.min(len);
        let mut after_cr = from
            .checked_sub(1)
            .is_some_and(|i| self.content.char(i) == '\r');
        let mut out = Breaks::default();
        for chunk in self.content.slice(from..to.clamp(from, len)).chunks() {
            for (at, _) in chunk.match_indices('\n') {
                let cr = match at.checked_sub(1) {
                    Some(before) => chunk.as_bytes().get(before) == Some(&b'\r'),
                    None => after_cr,
                };
                if cr {
                    out.crlf = add_or(out.crlf, 1, usize::MAX);
                } else {
                    out.lf = add_or(out.lf, 1, usize::MAX);
                }
            }
            if !chunk.is_empty() {
                after_cr = chunk.ends_with('\r');
            }
        }
        out
    }

    /// The whole buffer's breaks: counted once, then kept up by every edit.
    fn breaks(&self) -> Breaks {
        if let Some(known) = self.line_breaks.get() {
            return known;
        }
        let counted = self.breaks_in(0, self.content.len_chars());
        self.line_breaks.set(Some(counted));
        counted
    }

    /// The breaks an edit of `from..to` can change, before it happens:
    /// `None` while nobody has asked for the counts.
    pub(super) fn breaks_before_edit(&self, from: usize, to: usize) -> Option<Breaks> {
        self.line_breaks.get()?;
        Some(self.breaks_in(from, add_or(to, 1, usize::MAX)))
    }

    /// Bring the counts up to date after an edit that left `from..to` where
    /// `before` was.
    pub(super) fn breaks_after_edit(&mut self, before: Option<Breaks>, from: usize, to: usize) {
        let (Some(before), Some(all)) = (before, self.line_breaks.get()) else {
            return;
        };
        let after = self.breaks_in(from, add_or(to, 1, usize::MAX));
        let moved =
            |all: usize, gone: usize, came: usize| add_or(sub_or(all, gone, 0), came, usize::MAX);
        self.line_breaks.set(Some(Breaks {
            crlf: moved(all.crlf, before.crlf, after.crlf),
            lf: moved(all.lf, before.lf, after.lf),
        }));
    }

    /// Whether the buffer holds both `\r\n` and bare `\n` breaks.
    #[must_use]
    pub fn mixed_line_endings(&self) -> bool {
        let b = self.breaks();
        b.crlf > 0 && b.lf > 0
    }

    /// The ending most of the buffer's breaks have (the first line's when
    /// they are even); `None` with no `\n` at all.
    fn dominant_ending(&self) -> Option<LineEnding> {
        let b = self.breaks();
        match b.crlf.cmp(&b.lf) {
            std::cmp::Ordering::Greater => Some(LineEnding::CrLf),
            std::cmp::Ordering::Less => Some(LineEnding::Lf),
            std::cmp::Ordering::Equal if b.lf == 0 => None,
            std::cmp::Ordering::Equal => LineEnding::from_break(match self.first_line_ending() {
                "CRLF" => "\r\n",
                _ => "\n",
            }),
        }
    }

    /// The ending the buffer's text has, for display: the configured one
    /// while there is no break to read it from.
    #[must_use]
    pub fn shown_line_ending(&self) -> LineEnding {
        self.dominant_ending()
            .or(self.preferred_ending)
            .unwrap_or(LineEnding::Lf)
    }

    /// The ending a new line break gets: the configured one
    /// ([`Code::set_preferred_line_ending`]), else the buffer's own, else LF.
    #[must_use]
    pub fn new_line_ending(&self) -> LineEnding {
        self.preferred_ending
            .or_else(|| self.dominant_ending())
            .unwrap_or(LineEnding::Lf)
    }

    /// Set the ending new breaks get whatever the buffer holds (an
    /// `.editorconfig` `end_of_line`, or an explicit conversion); `None`
    /// goes back to the buffer's own. Existing breaks are not changed.
    pub fn set_preferred_line_ending(&mut self, ending: Option<LineEnding>) {
        self.preferred_ending = ending;
    }

    /// `text` with its `\n` and `\r\n` breaks written as
    /// [`Code::new_line_ending`]. A buffer with no break of its own and no
    /// configured ending takes the ending `text` brings. A lone `\r` stays.
    #[must_use]
    pub fn with_line_ending<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if !text.contains('\n') {
            return Cow::Borrowed(text);
        }
        let ending = self
            .preferred_ending
            .or_else(|| self.dominant_ending())
            .unwrap_or(if text.contains("\r\n") {
                LineEnding::CrLf
            } else {
                LineEnding::Lf
            });
        let lf = text.replace("\r\n", "\n");
        match ending {
            LineEnding::Lf => Cow::Owned(lf),
            other => Cow::Owned(lf.replace('\n', other.as_str())),
        }
    }

    /// Whether char offset `pos` is between the `\r` and the `\n` of a CRLF.
    #[must_use]
    pub fn splits_crlf(&self, pos: usize) -> bool {
        pos > 0
            && pos < self.content.len_chars()
            && self.content.char(pos) == '\n'
            && pos
                .checked_sub(1)
                .is_some_and(|i| self.content.char(i) == '\r')
    }

    /// The position after the character, or the CRLF, at `pos`.
    #[must_use]
    pub fn next_char_boundary(&self, pos: usize) -> usize {
        let next = add_or(pos, 1, usize::MAX);
        if self.splits_crlf(next) {
            add_or(next, 1, usize::MAX)
        } else {
            next.min(self.content.len_chars())
        }
    }

    /// The position before the character, or the CRLF, that ends at `pos`.
    #[must_use]
    pub fn prev_char_boundary(&self, pos: usize) -> usize {
        let prev = sub_or(pos, 1, 0);
        if self.splits_crlf(prev) {
            sub_or(prev, 1, 0)
        } else {
            prev
        }
    }
}
