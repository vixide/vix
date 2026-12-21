//! A buffer whose syntax tree waits until it is shown (T1039): a restored
//! session's background tabs are built with their grammar but not parsed,
//! so restoring 50 files does not parse 50 files. Until [`Code::wake`] the
//! buffer behaves as one whose first background parse has not landed yet
//! (T121): no tree, so no highlights, folds or syntax ranges, while text,
//! edits and undo work as always. Edits move the parse generation only; the
//! wake parses the text as it then is.

use super::{Code, HashMap, Result, Rope, add_u64_or};

/// Whether a buffer's first syntax parse has run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FirstParse {
    /// Parsed, or parsing on the worker, as every buffer but a dormant one.
    Done,
    /// Waiting for [`Code::wake`].
    Waiting,
}

impl FirstParse {
    /// `Waiting` for a dormant buffer, else `Done`.
    pub(super) const fn from_dormant(dormant: bool) -> Self {
        if dormant { Self::Waiting } else { Self::Done }
    }
}

impl Code {
    /// [`Code::from_rope`] without the first parse: the grammar, highlight
    /// query and injections are set up, the tree waits for [`Code::wake`].
    /// A language with no grammar is plain text, as with `from_rope`.
    ///
    /// # Errors
    ///
    /// As [`Code::from_rope`].
    pub fn from_rope_dormant(
        content: Rope,
        lang: &str,
        custom_highlights: Option<HashMap<String, String>>,
    ) -> Result<Self> {
        Self::build(content, lang, custom_highlights, true)
    }

    /// Whether the buffer is still waiting for its first parse
    /// ([`Code::from_rope_dormant`]).
    #[must_use]
    pub fn is_dormant(&self) -> bool {
        self.first_parse == FirstParse::Waiting
    }

    /// Run the first parse of a dormant buffer, synchronously or on the
    /// background worker as any parse of its size. Returns `true` when it
    /// was dormant; a no-op otherwise.
    pub fn wake(&mut self) -> bool {
        if self.first_parse == FirstParse::Done {
            return false;
        }
        self.first_parse = FirstParse::Done;
        // As the initial async parse does: a fresh generation, so the
        // request is told apart from "nothing installed yet".
        self.edit_gen = add_u64_or(self.edit_gen, 1, 0);
        self.schedule_reparse();
        true
    }
}

#[cfg(test)]
#[path = "dormant_tests.rs"]
mod tests;
