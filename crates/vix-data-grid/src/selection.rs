//! Row selection (T1031): a set of selected rows kept by a stable row id,
//! apart from the cell cursor, so a sort or a filter keeps it.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

/// A row's identity in its grid, kept while rows are sorted, filtered,
/// inserted or deleted (the Table Editor numbers its rows as it reads or
/// inserts them; the results grid and Column View use the row's place in
/// arrival or outline order, which a sort or filter never changes).
pub type RowId = u64;

/// What the header's checkbox shows for the visible rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeaderCheck {
    /// No visible row is selected.
    Empty,
    /// Some visible rows are selected, not all.
    Partial,
    /// Every visible row is selected (and there is one).
    Checked,
}

/// How many rows are selected, for the status line's "N of M selected".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct SelectionCount {
    /// Selected rows that are shown.
    pub selected: usize,
    /// Rows shown.
    pub visible: usize,
    /// Selected rows the filter hides (counted apart).
    pub hidden: usize,
}

/// The selected rows of one grid, by [`RowId`].
#[derive(Debug, Clone, Default)]
pub struct Selection {
    /// The selected ids.
    ids: BTreeSet<RowId>,
    /// Given anew, from one counter for every selection, when `ids` changes:
    /// two selections with one stamp hold the same rows, so what was worked
    /// out for a stamp can be kept (T1180).
    stamp: u64,
}

/// Selections are equal when they hold the same rows, however they came to.
impl PartialEq for Selection {
    fn eq(&self, other: &Self) -> bool {
        self.ids == other.ids
    }
}

impl Eq for Selection {}

impl Selection {
    /// Nothing selected.
    #[must_use]
    pub fn new() -> Self {
        Selection::default()
    }

    /// See the `stamp` field.
    pub(crate) fn stamp(&self) -> u64 {
        self.stamp
    }

    /// Take a new stamp after a change.
    fn changed(&mut self) {
        static STAMPS: AtomicU64 = AtomicU64::new(1);
        self.stamp = STAMPS.fetch_add(1, Ordering::Relaxed);
    }

    /// Whether row `id` is selected.
    #[must_use]
    pub fn contains(&self, id: RowId) -> bool {
        self.ids.contains(&id)
    }

    /// How many rows are selected, shown or not.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether no row is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The selected ids, in id order.
    pub fn ids(&self) -> impl Iterator<Item = RowId> + '_ {
        self.ids.iter().copied()
    }

    /// Select row `id` if it was not, clear it if it was; true when it is
    /// selected now.
    pub fn toggle(&mut self, id: RowId) -> bool {
        self.changed();
        if self.ids.remove(&id) {
            false
        } else {
            self.ids.insert(id);
            true
        }
    }

    /// Select row `id` (T1032).
    pub fn insert(&mut self, id: RowId) {
        if self.ids.insert(id) {
            self.changed();
        }
    }

    /// Select exactly `ids`, clearing every other row (T1032).
    pub fn replace(&mut self, ids: impl IntoIterator<Item = RowId>) {
        let ids: BTreeSet<RowId> = ids.into_iter().collect();
        if ids != self.ids {
            self.ids = ids;
            self.changed();
        }
    }

    /// Clear every selected row.
    pub fn clear(&mut self) {
        if !self.ids.is_empty() {
            self.ids.clear();
            self.changed();
        }
    }

    /// Keep only the rows `alive` says still exist (after a delete).
    pub fn retain(&mut self, mut alive: impl FnMut(RowId) -> bool) {
        let before = self.ids.len();
        self.ids.retain(|id| alive(*id));
        if self.ids.len() != before {
            self.changed();
        }
    }

    /// The header checkbox's state over the `visible` rows.
    #[must_use]
    pub fn header(&self, visible: impl IntoIterator<Item = RowId>) -> HeaderCheck {
        if self.ids.is_empty() {
            return HeaderCheck::Empty;
        }
        let (mut any, mut all, mut none) = (false, true, true);
        for id in visible {
            any = true;
            if self.ids.contains(&id) {
                none = false;
            } else {
                all = false;
            }
            if !all && !none {
                return HeaderCheck::Partial;
            }
        }
        match (any, all, none) {
            (true, true, _) => HeaderCheck::Checked,
            (_, _, true) => HeaderCheck::Empty,
            _ => HeaderCheck::Partial,
        }
    }

    /// The header box clicked, or `Ctrl+A`: select every visible row, or,
    /// when every one already is, clear them. Rows the filter hides keep
    /// their state. True when the rows are selected now.
    pub fn toggle_all(&mut self, visible: &[RowId]) -> bool {
        self.changed();
        if self.header(visible.iter().copied()) == HeaderCheck::Checked {
            for id in visible {
                self.ids.remove(id);
            }
            false
        } else {
            self.ids.extend(visible.iter().copied());
            true
        }
    }

    /// The counts for the status line, over the `visible` rows.
    #[must_use]
    pub fn count(&self, visible: &[RowId]) -> SelectionCount {
        let selected = visible.iter().filter(|id| self.ids.contains(id)).count();
        SelectionCount {
            selected,
            visible: visible.len(),
            hidden: crate::sub_or(self.ids.len(), selected, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_and_the_header_states() {
        let mut s = Selection::new();
        let visible = [1, 2, 3];
        assert_eq!(s.header(visible), HeaderCheck::Empty);
        assert!(s.toggle(2));
        assert_eq!(s.header(visible), HeaderCheck::Partial);
        assert!(s.toggle_all(&visible));
        assert_eq!(s.header(visible), HeaderCheck::Checked);
        assert!(!s.toggle_all(&visible), "again clears them");
        assert_eq!(s.header(visible), HeaderCheck::Empty);
        assert!(s.is_empty());
        assert!(s.toggle(3));
        assert!(!s.toggle(3));
        assert_eq!(s.header([]), HeaderCheck::Empty);
    }

    #[test]
    fn hidden_rows_stay_selected_and_are_counted_apart() {
        let mut s = Selection::new();
        s.toggle_all(&[1, 2, 3, 4]);
        // A filter now shows only rows 2 and 5.
        let visible = [2, 5];
        assert_eq!(s.header(visible), HeaderCheck::Partial);
        let count = s.count(&visible);
        assert_eq!((count.selected, count.visible, count.hidden), (1, 2, 3));
        // Select-all over the filtered rows adds 5 and leaves 1, 3, 4 alone.
        assert!(s.toggle_all(&visible));
        assert_eq!(s.ids().collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        assert!(!s.toggle_all(&visible));
        assert_eq!(s.ids().collect::<Vec<_>>(), vec![1, 3, 4]);
        s.retain(|id| id != 3);
        assert_eq!(s.len(), 2);
        s.clear();
        assert!(!s.contains(1));
    }

    #[test]
    fn insert_selects_a_row_once() {
        let mut s = Selection::new();
        s.insert(3);
        s.insert(3);
        assert!(s.contains(3));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn the_header_box_is_checked_partial_or_empty_over_the_visible_rows() {
        let mut s = Selection::new();
        s.insert(3);
        s.insert(4);
        assert_eq!(
            s.header([3, 4]),
            HeaderCheck::Checked,
            "every visible row selected"
        );
        assert_eq!(s.header([3, 4, 5]), HeaderCheck::Partial);
        assert_eq!(
            s.header([7, 8]),
            HeaderCheck::Empty,
            "the selected rows are hidden"
        );
    }
}
