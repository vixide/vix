//! Typing joins one undo step (T1025): consecutive one-character insertions
//! at the advancing caret (or at every caret, with several) are folded into one state of the undo tree, so one
//! Undo takes back a word, not a letter, and the 1,000-state cap holds about
//! 1,000 words. Backspace and Delete runs fold the same way.
//!
//! A run ends (is sealed) after a typed space, tab or newline, which stays
//! in the run it ends; at an edit that is not one typed character (a paste,
//! a newline with its indent, a replaced selection or several selections); at a
//! character typed anywhere but where the last one ended, which is also how a
//! caret move or a click shows; when typing turns into deleting or back; after
//! an Undo, a Redo or a restored history; after a pause longer than the undo
//! pause (default 1 s; [`set_default_undo_pause`] for the thread, [`Code::set_undo_pause`]
//! for one buffer; zero turns joining off); and
//! whenever the host calls [`Code::seal_undo_step`] (on a save, a focus change,
//! or the Vi keymap's Normal-mode keys).

use std::time::{Duration, Instant};

use super::{Code, EditBatch, EditKind, add_or};
use crate::history::{CaretPos, StepCarets};

thread_local! {
    /// This thread's undo pause for buffers without their own (1 s unless a
    /// host sets it, from the `undo_pause_ms` setting in Vix).
    static DEFAULT_PAUSE: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::from_secs(1)) };
}

/// Set this thread's default undo pause (T1025): a character typed after a
/// longer pause starts a new undo step, in every buffer that has no pause of
/// its own ([`Code::set_undo_pause`]). `Duration::ZERO` makes every typed
/// character its own step. Takes effect at the next typed character.
pub fn set_default_undo_pause(pause: Duration) {
    DEFAULT_PAUSE.with(|p| p.set(pause));
}

/// The open typing run, if any, and the pause that ends one.
#[derive(Default)]
pub(super) struct Typing {
    /// The run being typed: `None` when sealed.
    run: Option<Run>,
    /// This buffer's own pause; `None` follows the thread's default.
    pause: Option<Duration>,
}

/// An open run of typed characters.
struct Run {
    /// The undo state the run started from; the run is everything after it.
    base: usize,
    /// The undo state the run's last character made: a commit that does not
    /// start here (an Undo came between) cannot join.
    tip: usize,
    /// Where the carets are after the run's last character.
    end: Carets,
    /// Deleting (Backspace or Delete) rather than typing.
    deleting: bool,
    /// When its last character came.
    last: Instant,
}

/// Where the carets of a typing step are.
#[derive(PartialEq, Eq)]
enum Carets {
    /// One caret: the offset of the character and the caret after it.
    One { offset: usize, end: usize },
    /// Several, as the step recorded them before and after (T1022).
    Many {
        before: Vec<CaretPos>,
        after: Vec<CaretPos>,
    },
}

/// What a committed batch is, when it is one typed or deleted character
/// at every caret.
pub(super) struct Typed {
    /// Where the carets were and went.
    carets: Carets,
    /// Deleted rather than typed.
    deleting: bool,
    /// A typed space, tab or newline: it ends the run it joins.
    seals: bool,
}

impl Typed {
    /// `batch` (with the carets around it, `carets`) as one typed or deleted
    /// character at every caret, or `None` for any other edit (longer text,
    /// a replaced selection, a caret that had nothing to delete).
    pub(super) fn of(batch: &EditBatch, carets: &StepCarets) -> Option<Self> {
        if let (Some(before), Some(after)) = (&carets.before, &carets.after) {
            return Self::many(batch, before, after);
        }
        let [edit] = batch.edits.as_slice() else {
            return None;
        };
        let state = batch.state_before?;
        if state.selection.is_some_and(|s| !s.is_empty()) {
            return None;
        }
        let (offset, text, deleting) = match &edit.kind {
            EditKind::Insert { offset, text } => (*offset, text, false),
            EditKind::Remove { offset, text } => (*offset, text, true),
        };
        let mut chars = text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return None;
        };
        let end = if deleting {
            offset
        } else {
            add_or(offset, 1, usize::MAX)
        };
        // The caret must be where the edit happened: at the insertion, or
        // on either side of the deleted character.
        let caret_ok = if deleting {
            state.offset == offset || state.offset == add_or(offset, 1, usize::MAX)
        } else {
            state.offset == offset
        };
        caret_ok.then_some(Self {
            carets: Carets::One { offset, end },
            deleting,
            seals: !deleting && is_break(ch),
        })
    }

    /// A multi-caret step: one character of the same kind at each caret,
    /// none of which had a selection.
    fn many(batch: &EditBatch, before: &[CaretPos], after: &[CaretPos]) -> Option<Self> {
        if batch.edits.len() != before.len() || before.len() != after.len() {
            return None;
        }
        if before
            .iter()
            .any(|&(pos, anchor)| anchor.is_some_and(|a| a != pos))
        {
            return None;
        }
        let mut deleting = None;
        let mut seals = false;
        for edit in &batch.edits {
            let (text, del) = match &edit.kind {
                EditKind::Insert { text, .. } => (text, false),
                EditKind::Remove { text, .. } => (text, true),
            };
            let mut chars = text.chars();
            let (Some(ch), None) = (chars.next(), chars.next()) else {
                return None;
            };
            if *deleting.get_or_insert(del) != del {
                return None;
            }
            seals |= !del && is_break(ch);
        }
        Some(Self {
            carets: Carets::Many {
                before: before.to_vec(),
                after: after.to_vec(),
            },
            deleting: deleting?,
            seals,
        })
    }

    /// Whether this character goes on `run`: same kind, where the run left
    /// the caret (Backspace ends just before it, Delete starts at it).
    fn continues(&self, run: &Run) -> bool {
        if self.deleting != run.deleting {
            return false;
        }
        match (&self.carets, &run.end) {
            (Carets::One { offset, .. }, Carets::One { end, .. }) => {
                *offset == *end || (self.deleting && add_or(*offset, 1, usize::MAX) == *end)
            }
            (Carets::Many { before, .. }, Carets::Many { after, .. }) => before == after,
            _ => false,
        }
    }

    /// Where the carets are after this step, for the next one to continue.
    fn end(self) -> Carets {
        match self.carets {
            Carets::One { end, .. } => Carets::One { offset: end, end },
            Carets::Many { after, .. } => Carets::Many {
                before: Vec::new(),
                after,
            },
        }
    }
}

/// A typed space, tab or newline ends the step it joins.
const fn is_break(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r')
}

impl Code {
    /// End the typing run, so the next typed character starts a new undo
    /// step (T1025). Hosts call it on a save, a focus change, and any
    /// other moment that should split typing; a no-op when nothing is open.
    pub fn seal_undo_step(&mut self) {
        self.steps.typing.run = None;
    }

    /// Set the undo pause (T1025): a character typed after a longer pause
    /// starts a new undo step. `Duration::ZERO` makes every typed
    /// character its own step, as before T1025.
    pub fn set_undo_pause(&mut self, pause: Duration) {
        self.steps.typing.pause = Some(pause);
        if pause.is_zero() {
            self.seal_undo_step();
        }
    }

    /// After a commit that moved the history from `before` to a new state:
    /// fold the state into the open run when `typed` continues it, then
    /// open, extend or seal the run.
    pub(super) fn join_typing(&mut self, typed: Option<Typed>, before: usize) {
        let now = Instant::now();
        let pause =
            (self.steps.typing.pause).unwrap_or_else(|| DEFAULT_PAUSE.with(std::cell::Cell::get));
        let Some(typed) = typed.filter(|_| !pause.is_zero()) else {
            self.seal_undo_step();
            return;
        };
        let joined = self.steps.typing.run.take().and_then(|run| {
            let fits = run.tip == before
                && typed.continues(&run)
                && now.saturating_duration_since(run.last) <= pause;
            (fits && self.history.squash_since(run.base)).then_some(run.base)
        });
        let base = joined.unwrap_or(before);
        let (seals, deleting) = (typed.seals, typed.deleting);
        self.steps.typing.run = (!seals).then(|| Run {
            base,
            tip: self.history.current(),
            end: typed.end(),
            deleting,
            last: now,
        });
    }
}

#[cfg(test)]
#[path = "coalesce_tests.rs"]
mod tests;
