//! The Table Editor under the pointer and the context menu
//! (`vix_data_grid::GridControl`, T1032 to T1034): rows are counted as
//! shown, the header not a row; deleting and duplicating rows are one undo
//! step each.

use vix_data_grid::{GridControl, RowId, Surface, View};

use crate::{Grid, add_or};

impl Grid {
    /// The stored indices (into `rows`, the header being 0) of the rows the
    /// context menu acts on: the selected ones, or the cursor's row.
    fn picked_stored(&self) -> Vec<usize> {
        let selection = self.view.selection();
        if selection.is_empty() {
            return self
                .row
                .checked_sub(1)
                .and_then(|_| self.stored(self.row))
                .into_iter()
                .collect();
        }
        (1..self.rows.len())
            .filter(|&s| self.ids.get(s).is_some_and(|id| selection.contains(*id)))
            .collect()
    }

    /// Delete the selected rows (or the cursor's), as one undo step.
    /// Returns how many went.
    pub fn delete_picked_rows(&mut self) -> usize {
        let picked = self.picked_stored();
        if picked.is_empty() {
            return 0;
        }
        self.push_undo();
        for &s in picked.iter().rev() {
            if s < self.rows.len() {
                self.rows.remove(s);
            }
            if s < self.ids.len() {
                self.ids.remove(s);
            }
        }
        let ids = &self.ids;
        self.view.selection_mut().retain(|id| ids.contains(&id));
        self.view.set_anchor(None);
        self.changed();
        self.reorder(None);
        picked.len()
    }

    /// Insert a copy of each selected row (or the cursor's) after it, as
    /// one undo step; the copies are selected in place of the originals.
    /// Returns how many were made.
    pub fn duplicate_picked_rows(&mut self) -> usize {
        let picked = self.picked_stored();
        if picked.is_empty() {
            return 0;
        }
        self.push_undo();
        let mut copies: Vec<RowId> = Vec::new();
        for &s in picked.iter().rev() {
            let Some(row) = self.rows.get(s).cloned() else {
                continue;
            };
            let at = add_or(s, 1, s);
            let id = self.next_id;
            self.next_id = self.next_id.checked_add(1).unwrap_or(self.next_id);
            self.rows.insert(at.min(self.rows.len()), row);
            // A copy is written the way its original was.
            if let Some(form) = self.ids.get(s).and_then(|id| self.forms.get(id)).cloned() {
                self.forms.insert(id, form);
            }
            self.ids.insert(at.min(self.ids.len()), id);
            copies.push(id);
        }
        self.view.selection_mut().replace(copies.iter().copied());
        self.changed();
        self.reorder(None);
        copies.len()
    }
}

impl GridControl for Grid {
    fn surface(&self) -> Surface {
        Surface::TableEditor
    }

    fn view(&self) -> &View {
        &self.view
    }

    fn view_mut(&mut self) -> &mut View {
        &mut self.view
    }

    fn shown_ids(&self) -> Vec<RowId> {
        self.visible_ids()
    }

    fn cursor_row(&self) -> Option<usize> {
        self.row.checked_sub(1)
    }

    fn set_cursor_row(&mut self, row: usize) {
        self.row = add_or(row, 1, self.row).min(self.order.len());
    }

    fn selectable(&self) -> bool {
        true
    }

    fn sort_by(&mut self, col: usize, add: bool) -> Option<String> {
        self.sort_column(col, add);
        None
    }

    fn headers(&self) -> Vec<String> {
        self.rows.first().cloned().unwrap_or_default()
    }

    fn action_rows(&self) -> Vec<Vec<String>> {
        self.picked_stored()
            .into_iter()
            .filter_map(|s| self.rows.get(s).cloned())
            .collect()
    }

    fn delete_rows(&mut self) -> Option<String> {
        let count = self.delete_picked_rows();
        Some(vix_data_grid::rows_deleted(count))
    }

    fn duplicate_rows(&mut self) -> Option<String> {
        let count = self.duplicate_picked_rows();
        Some(vix_data_grid::rows_duplicated(count))
    }
}
