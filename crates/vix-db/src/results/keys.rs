//! The keys every grid shares (`vix_data_grid::KEYS`, T1030) and row
//! selection (T1031), as the results grid does them. The selection lives in
//! `Browser::grid_view` (its `Grid`'s fields are public, so it holds no
//! more), keyed by a row's index in arrival order.

use std::borrow::Cow;

use vix_data_grid::{GridCommand, GridControl, Refusal, RowId, SelectionCount};
use vix_input::KeyEvent;

use super::cell;
use crate::Browser;

impl Browser {
    /// A key from the shared table in the results grid; false when `key`
    /// is not one, for the grid's own keys to have.
    pub(crate) fn results_grid_key(&mut self, key: &KeyEvent, page: usize) -> bool {
        let Some(command) = vix_data_grid::command(key) else {
            return false;
        };
        let shown = self.shown_rows();
        let at = (self.grid.sel, self.grid.cur_col);
        let size = (shown.len(), self.grid.headers.len());
        if command.is_extend() {
            if let Some((row, _)) = vix_data_grid::moved(command, at, size, page) {
                let from = self.grid.sel;
                vix_data_grid::extend_by_key(self, from, row);
            }
            return true;
        }
        if let Some((row, col)) = vix_data_grid::moved(command, at, size, page) {
            (self.grid.sel, self.grid.cur_col) = (row, col);
            return true;
        }
        match command {
            GridCommand::Sort => self.sort_results(self.grid.cur_col, false),
            GridCommand::AddSort => self.sort_results(self.grid.cur_col, true),
            GridCommand::FitColumn => GridControl::fit_column(self, self.grid.cur_col),
            GridCommand::Filter => self.grid.filtering = true,
            GridCommand::FindNext => self.find_in_results(&shown, true),
            GridCommand::FindPrevious => self.find_in_results(&shown, false),
            GridCommand::Widen => self.grid_view.adjust_width(self.grid.cur_col, 1),
            GridCommand::Narrow => self.grid_view.adjust_width(self.grid.cur_col, -1),
            GridCommand::CopyCell => match self.shown_selected_cell().map(str::to_string) {
                Some(text) => self.yank_with(&text, vix_data_grid::copied(command, 1)),
                None => self.message = Some(vix_data_grid::refused(Refusal::NothingToCopy)),
            },
            GridCommand::CopyRows => self.copy_result_rows(&shown),
            GridCommand::ToggleRow => {
                if let Some(id) = shown
                    .get(self.grid.sel)
                    .and_then(|r| RowId::try_from(*r).ok())
                {
                    self.grid_view.selection_mut().toggle(id);
                }
            }
            GridCommand::ToggleAll => {
                let ids = ids_of(&shown);
                self.grid_view.selection_mut().toggle_all(&ids);
            }
            _ => return false,
        }
        true
    }

    /// Move to the next (or previous) shown cell containing the filter text.
    fn find_in_results(&mut self, shown: &[usize], forward: bool) {
        if self.grid.filter.is_empty() {
            self.message = Some(vix_data_grid::refused(Refusal::NoQuery));
            return;
        }
        let rows = &self.grid.rows;
        let size = (shown.len(), self.grid.headers.len());
        let at = (self.grid.sel, self.grid.cur_col);
        let found = vix_data_grid::find(size, at, forward, &self.grid.filter, |r, c| {
            Cow::Borrowed(
                shown
                    .get(r)
                    .and_then(|i| rows.get(*i))
                    .map_or("", |row| cell(row, c)),
            )
        });
        match found {
            Some((row, col)) => (self.grid.sel, self.grid.cur_col) = (row, col),
            None => self.message = Some(vix_data_grid::not_found(&self.grid.filter)),
        }
    }

    /// Copy the selected rows (in the order shown, rows the filter hides
    /// after them), or the cursor's row when none is, as tab-separated text.
    fn copy_result_rows(&mut self, shown: &[usize]) {
        let selection = self.grid_view.selection();
        let picked: Vec<usize> = if selection.is_empty() {
            shown.get(self.grid.sel).copied().into_iter().collect()
        } else {
            let hidden = (0..self.grid.rows.len()).filter(|r| !shown.contains(r));
            shown
                .iter()
                .copied()
                .chain(hidden)
                .filter(|r| RowId::try_from(*r).is_ok_and(|id| selection.contains(id)))
                .collect()
        };
        if picked.is_empty() {
            self.message = Some(vix_data_grid::refused(Refusal::NothingToCopy));
            return;
        }
        let text = vix_data_grid::tsv(picked.iter().filter_map(|r| {
            let row = self.grid.rows.get(*r)?;
            Some(row.iter().map(|c| Cow::Borrowed(c.as_str())).collect())
        }));
        self.yank_with(
            &text,
            vix_data_grid::copied(GridCommand::CopyRows, picked.len()),
        );
    }

    /// Load a new result into the grid (`Grid::set`) and clear the row
    /// selection, whose ids named the old result's rows. The result is not
    /// editable: the edit target, key columns and staged changes go with the
    /// rows they were for, and a preview sets them again (T1163).
    pub(crate) fn set_results(&mut self, headers: Vec<String>, rows: Vec<Vec<String>>) {
        self.set_uneditable();
        self.grid.set(headers, rows);
        self.sort_keys.clear();
        self.grid_view.selection_mut().clear();
        self.grid_view.set_anchor(None);
    }

    /// How many result rows are selected, for the pane's title.
    #[must_use]
    pub fn results_selection(&self) -> SelectionCount {
        self.grid_view
            .selection()
            .count(&ids_of(&self.shown_rows()))
    }

    /// Toggle the selection of shown row `n` (a click on its box).
    pub fn toggle_result_row(&mut self, n: usize) {
        if let Some(id) = self
            .shown_rows()
            .get(n)
            .and_then(|r| RowId::try_from(*r).ok())
        {
            self.grid_view.selection_mut().toggle(id);
        }
    }

    /// Select every shown row, or clear them (a click on the header's box).
    pub fn toggle_all_result_rows(&mut self) {
        let ids = ids_of(&self.shown_rows());
        self.grid_view.selection_mut().toggle_all(&ids);
    }
}

/// The ids of rows given by their arrival index.
pub(super) fn ids_of(rows: &[usize]) -> Vec<RowId> {
    rows.iter()
        .filter_map(|r| RowId::try_from(*r).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use vix_data_grid::{GridCommand, KEYS};
    use vix_input::KeyCode;

    use crate::test_support::{press, typed, workbench};
    use crate::{Browser, Pages, Pane, View};

    fn results() -> Browser {
        let mut b = workbench(false, &[]);
        b.focus = Pane::Results;
        b.set_results(
            vec!["id".into(), "name".into(), "n".into()],
            vec![
                vec!["3".into(), "b".into(), "x".into()],
                vec!["1".into(), "a".into(), "y".into()],
                vec!["2".into(), "c".into(), "x".into()],
            ],
        );
        b
    }

    #[test]
    fn every_shared_key_works_in_the_results_grid() {
        for row in KEYS {
            for binding in row.keys {
                let mut b = results();
                press(&mut b, KeyCode::Down);
                press(&mut b, KeyCode::Right);
                let before = (b.grid.sel, b.grid.cur_col);
                b.handle_key(binding.event(), Pages::default());
                let at = (b.grid.sel, b.grid.cur_col);
                let token = binding.token();
                assert_eq!(b.focus, Pane::Results, "{token}");
                match row.command {
                    GridCommand::Up | GridCommand::PageUp | GridCommand::FirstRow => {
                        assert_eq!(at, (0, 1), "{token}");
                    }
                    GridCommand::Down | GridCommand::PageDown | GridCommand::LastRow => {
                        assert_eq!(at, (2, 1), "{token}");
                    }
                    GridCommand::Left | GridCommand::FirstColumn => {
                        assert_eq!(at, (1, 0), "{token}");
                    }
                    GridCommand::Right | GridCommand::LastColumn => {
                        assert_eq!(at, (1, 2), "{token}");
                    }
                    GridCommand::Sort => assert_eq!(b.grid.filtered(), vec![1, 0, 2], "{token}"),
                    GridCommand::Filter => assert!(b.grid.filtering, "{token}"),
                    GridCommand::FindNext | GridCommand::FindPrevious => {
                        assert_eq!(at, before, "{token}");
                        assert!(b.message.is_some(), "{token}: no query is said");
                    }
                    GridCommand::Widen => assert_eq!(b.grid_view.width_adjustment(1), 1),
                    GridCommand::Narrow => assert_eq!(b.grid_view.width_adjustment(1), -1),
                    GridCommand::CopyCell => {
                        assert_eq!(vix_clipboard::get().ok().as_deref(), Some("a"), "{token}");
                    }
                    GridCommand::CopyRows => {
                        let copied = vix_clipboard::get().ok();
                        assert_eq!(copied.as_deref(), Some("1\ta\ty"), "{token}");
                    }
                    GridCommand::ToggleRow => {
                        assert_eq!(b.results_selection().selected, 1, "{token}");
                    }
                    GridCommand::ToggleAll => {
                        assert_eq!(b.results_selection().selected, 3, "{token}");
                        assert_ne!(b.view, View::Ask, "Ctrl+A in the grid is not Ask AI");
                    }
                    GridCommand::ExtendUp | GridCommand::ExtendPageUp => {
                        assert_eq!(at, (0, 1), "{token}");
                        assert_eq!(b.results_selection().selected, 2, "{token}");
                    }
                    GridCommand::ExtendDown | GridCommand::ExtendPageDown => {
                        assert_eq!(at, (2, 1), "{token}");
                        assert_eq!(b.results_selection().selected, 2, "{token}");
                    }
                    GridCommand::AddSort => {
                        assert_eq!(b.grid.filtered(), vec![1, 0, 2], "{token}: the first key");
                    }
                    // Before a frame the fit is the narrowest hand width.
                    GridCommand::FitColumn => {
                        assert_eq!(b.grid_view.hand_widths().get(1), Some(&Some(3)), "{token}");
                    }
                    GridCommand::ContextMenu => assert_eq!(at, before, "{token}: the host's"),
                    other => panic!("{other:?} is not tested"),
                }
            }
        }
    }

    #[test]
    fn the_selection_survives_sort_and_filter_and_a_new_result_clears_it() {
        let mut b = results();
        press(&mut b, KeyCode::Char(' ')); // the row 3,b,x
        press(&mut b, KeyCode::Char('s')); // ascending by id
        assert_eq!(b.grid.filtered(), vec![1, 2, 0]);
        assert_eq!(b.results_selection().selected, 1);
        press(&mut b, KeyCode::Char('/'));
        typed(&mut b, "y");
        press(&mut b, KeyCode::Enter);
        let count = b.results_selection();
        assert_eq!((count.selected, count.visible, count.hidden), (0, 1, 1));
        press(&mut b, KeyCode::Char('n'));
        assert_eq!(b.grid.cur_col, 2, "found y");
        press(&mut b, KeyCode::Char('/'));
        press(&mut b, KeyCode::Esc);
        b.toggle_result_row(0); // 1,a,y
        press(&mut b, KeyCode::Char('Y'));
        let copied = vix_clipboard::get().ok();
        assert_eq!(copied.as_deref(), Some("1\ta\ty\n3\tb\tx"));
        b.toggle_all_result_rows();
        assert_eq!(b.results_selection().selected, 3);
        b.set_results(vec!["k".into()], vec![vec!["v".into()]]);
        assert_eq!(
            b.results_selection().selected,
            0,
            "a new result starts unselected"
        );
    }
}
