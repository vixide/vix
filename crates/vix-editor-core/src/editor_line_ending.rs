//! The editor's view of its buffer's line breaks (T1123): which ending the
//! buffer has, the one new breaks get, and keeping the cursor out of the
//! middle of a CRLF.

use super::{Editor, sub_or};
use crate::code::LineEnding;

impl Editor {
    /// Clamp the cursor so it stays within the buffer.
    pub fn fit_cursor(&mut self) {
        let len = self.code.len_chars();
        self.cursor = self.cursor.min(len);
        // Never between the two characters of a CRLF (T1123).
        if self.code.splits_crlf(self.cursor) {
            self.cursor = sub_or(self.cursor, 1, 0);
        }
    }

    /// The buffer's line ending: `"LF"`, `"CRLF"` or `"CR"` — the one most of
    /// its breaks have (see [`Editor::mixed_line_endings`]), or the configured
    /// one while it has none.
    pub fn line_ending(&self) -> &'static str {
        match self.code.shown_line_ending() {
            LineEnding::CrLf => "CRLF",
            LineEnding::Cr => "CR",
            _ => "LF",
        }
    }

    /// Whether the buffer holds both CRLF and LF breaks.
    #[must_use]
    pub fn mixed_line_endings(&self) -> bool {
        self.code.mixed_line_endings()
    }

    /// The characters a new line break in this buffer gets.
    #[must_use]
    pub fn new_line(&self) -> &'static str {
        self.code.new_line_ending().as_str()
    }

    /// `text` with its line breaks written the way this buffer's new ones are
    /// ([`Code::with_line_ending`](crate::code::Code::with_line_ending)).
    #[must_use]
    pub fn with_line_ending<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        self.code.with_line_ending(text)
    }

    /// Set the ending new breaks get whatever the buffer holds (`.editorconfig`
    /// `end_of_line`, or an explicit conversion); `None` goes back to the
    /// buffer's own. Existing breaks are not changed.
    pub fn set_preferred_line_ending(&mut self, ending: Option<LineEnding>) {
        self.code.set_preferred_line_ending(ending);
    }
}
