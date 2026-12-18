//! Every caret of an undo step (T1022): a multi-caret edit records each
//! caret and selection as they were before and after it, beside the batch,
//! so Undo and Redo put all of them back instead of collapsing them into
//! the primary. A one-caret edit records nothing here; its
//! [`EditState`](crate::code::EditState)s say all there is.
//!
//! Persisted histories (`vix-undo-store`, JSON) carry the record as an
//! optional `carets` field of a state: files written before T1022 have none
//! and load as before, and an older Vix reading a newer file ignores it.

use super::History;

/// One caret as `(cursor, anchor)`: the anchor is the selection's other
/// end, `None` for a bare caret. The primary caret comes first.
pub(crate) type CaretPos = (usize, Option<usize>);

/// The carets around one undo step; `None` where the step had just one.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct StepCarets {
    /// Every caret before the step, restored by Undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) before: Option<Vec<CaretPos>>,
    /// Every caret after the step, restored by Redo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) after: Option<Vec<CaretPos>>,
}

impl StepCarets {
    /// Whether there is nothing to record (both sides had one caret).
    pub(crate) const fn is_empty(&self) -> bool {
        self.before.is_none() && self.after.is_none()
    }
}

impl History {
    /// [`History::push`], recording the step's carets with it when there is
    /// anything to record.
    pub(crate) fn push_with_carets(&mut self, batch: crate::code::EditBatch, carets: StepCarets) {
        self.push(batch);
        if !carets.is_empty()
            && let Some(node) = self.node_mut(self.current)
        {
            node.carets = Some(Box::new(carets));
        }
    }

    /// The carets recorded with state `seq`, if it had more than one.
    pub(crate) fn carets_of(&self, seq: usize) -> Option<&StepCarets> {
        self.node(seq).and_then(|n| n.carets.as_deref())
    }

    /// The carets of the states in `chain` folded into one: the first
    /// state's carets before and the last one's after.
    pub(super) fn squashed_carets(&self, chain: &[usize]) -> Option<Box<StepCarets>> {
        let before = chain
            .first()
            .and_then(|&s| self.carets_of(s))
            .and_then(|c| c.before.clone());
        let after = chain
            .last()
            .and_then(|&s| self.carets_of(s))
            .and_then(|c| c.after.clone());
        let carets = StepCarets { before, after };
        (!carets.is_empty()).then(|| Box::new(carets))
    }
}
