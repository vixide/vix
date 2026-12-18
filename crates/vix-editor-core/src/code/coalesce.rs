//! Typing joins one undo step (T1025): consecutive one-character insertions
//! at the advancing caret are folded into one state of the undo tree, so one
//! Undo takes back a word, not a letter, and the 1,000-state cap holds about
//! 1,000 words. Backspace and Delete runs fold the same way.
//!
//! A run ends (is sealed) after a typed space, tab or newline, which stays
//! in the run it ends; at an edit that is not one typed character (a paste,
//! a newline with its indent, a replaced selection, a multi-caret edit); at a
//! character typed anywhere but where the last one ended, which is also how a
//! caret move or a click shows; when typing turns into deleting or back; after
//! an Undo, a Redo or a restored history; after a pause longer than the undo
//! pause (default 1 s; [`set_default_undo_pause`] for the thread, [`Code::set_undo_pause`]
//! for one buffer; zero turns joining off); and
//! whenever the host calls [`Code::seal_undo_step`] (on a save, a focus or tab
//! change, or the Vi keymap's Normal-mode keys).

use std::time::{Duration, Instant};

use super::{Code, EditBatch, EditKind, add_or};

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
    /// Where the caret is after the run's last character.
    end: usize,
    /// Deleting (Backspace or Delete) rather than typing.
    deleting: bool,
    /// When its last character came.
    last: Instant,
}

/// What a committed batch is, when it is one typed or deleted character.
#[derive(Clone, Copy)]
pub(super) struct Typed {
    /// Where the character went in or came out.
    offset: usize,
    /// The caret after it.
    end: usize,
    /// Deleted rather than typed.
    deleting: bool,
    /// A typed space, tab or newline: it ends the run it joins.
    seals: bool,
}

impl Typed {
    /// `batch` as one typed or deleted character, or `None` for any other
    /// edit (several edits, longer text, a replaced selection).
    pub(super) fn of(batch: &EditBatch) -> Option<Self> {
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
            offset,
            end,
            deleting,
            seals: !deleting && matches!(ch, ' ' | '\t' | '\n' | '\r'),
        })
    }

    /// Whether this character goes on `run`: same kind, where the run left
    /// the caret (Backspace ends just before it, Delete starts at it).
    fn continues(&self, run: &Run) -> bool {
        self.deleting == run.deleting
            && if self.deleting {
                add_or(self.offset, 1, usize::MAX) == run.end || self.offset == run.end
            } else {
                self.offset == run.end
            }
    }
}

impl Code {
    /// End the typing run, so the next typed character starts a new undo
    /// step (T1025). Hosts call it on a save, a focus or tab change, and any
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
        self.steps.typing.run = (!typed.seals).then(|| Run {
            base,
            tip: self.history.current(),
            end: typed.end,
            deleting: typed.deleting,
            last: now,
        });
    }
}

#[cfg(test)]
#[path = "coalesce_tests.rs"]
mod tests;
