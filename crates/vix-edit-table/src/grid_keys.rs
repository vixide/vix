//! The keys every grid shares (`vix_data_grid::KEYS`, T1030) and row
//! selection (T1031), as the Table Editor does them.

use std::borrow::Cow;

use vix_data_grid::{GridCommand, Refusal, RowId, SelectionCount, Summary};
use vix_input::{KeyCode, KeyEvent};

use crate::{Grid, Mode, add_or};

impl Grid {
    /// Do a command from the shared key table; `page` rows to a page.
    pub(crate) fn grid_command(&mut self, command: GridCommand, page: usize) {
        let at = (self.row, self.col);
        let size = (self.row_count(), self.col_count());
        if command.is_extend() {
            if let Some((row, _)) = vix_data_grid::moved(command, at, size, page) {
                // Rows here count the header as 0; the selection's do not.
                match (self.row.checked_sub(1), row.checked_sub(1)) {
                    (Some(from), Some(to)) => vix_data_grid::extend_by_key(self, from, to),
                    _ => self.row = row,
                }
            }
            return;
        }
        if let Some((row, col)) = vix_data_grid::moved(command, at, size, page) {
            (self.row, self.col) = (row, col);
            return;
        }
        match command {
            GridCommand::Sort => self.sort_column(self.col, false),
            GridCommand::AddSort => self.sort_column(self.col, true),
            GridCommand::FitColumn => self.view.fit_width(self.col),
            GridCommand::Filter => {
                self.mode = Mode::Filter;
                self.filter.clear();
                self.refilter();
            }
            GridCommand::FindNext => self.find(true),
            GridCommand::FindPrevious => self.find(false),
            GridCommand::Widen => self.view.adjust_width(self.col, 1),
            GridCommand::Narrow => self.view.adjust_width(self.col, -1),
            GridCommand::CopyCell => {
                self.copied = Some(self.cell(self.row, self.col).to_string());
                self.status = Some(vix_data_grid::copied(command, 1));
            }
            GridCommand::CopyRows => self.copy_rows(),
            GridCommand::ToggleRow => match self.row.checked_sub(1) {
                Some(n) => {
                    if let Some(id) = self.shown_id(n) {
                        self.view.selection_mut().toggle(id);
                    }
                }
                None => self.toggle_all(),
            },
            GridCommand::ToggleAll => self.toggle_all(),
            _ => {}
        }
    }

    /// Cycle the sort on column `col`, or with `add` add it as a further
    /// key (T1034), the cursor staying on its row.
    pub(crate) fn sort_column(&mut self, col: usize, add: bool) {
        let keep = self.cursor_id();
        self.col = col.min(crate::last_index(self.col_count()));
        self.sorts = if add {
            vix_data_grid::add_sort_key(&self.sorts, self.col)
        } else {
            vix_data_grid::cycle_sort_keys(&self.sorts, self.col)
        };
        // Saving writes the order shown, so a sort is an unsaved change.
        self.changed();
        self.reorder(keep);
    }

    /// A key while the filter is typed: each keystroke filters the rows
    /// again; Enter keeps the filter, Esc clears it.
    pub(crate) fn filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.mode = Mode::Normal,
            KeyCode::Esc => {
                self.filter.clear();
                self.mode = Mode::Normal;
                self.refilter();
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.refilter();
            }
            KeyCode::Char(c) => {
                self.filter.push(c);
                self.refilter();
            }
            _ => {}
        }
    }

    /// Show the rows the filter keeps, the cursor staying on its row when
    /// that row is still shown.
    fn refilter(&mut self) {
        let keep = self.cursor_id();
        self.bump();
        self.reorder(keep);
    }

    /// Move to the next (or previous) shown cell containing the filter text.
    fn find(&mut self, forward: bool) {
        if self.filter.is_empty() {
            self.status = Some(vix_data_grid::refused(Refusal::NoQuery));
            return;
        }
        let size = (self.row_count(), self.col_count());
        let found =
            vix_data_grid::find(size, (self.row, self.col), forward, &self.filter, |r, c| {
                Cow::Borrowed(self.cell(r, c))
            });
        match found {
            Some((row, col)) => (self.row, self.col) = (row, col),
            None => self.status = Some(vix_data_grid::not_found(&self.filter)),
        }
    }

    /// Copy the selected rows (hidden ones too), in the order shown with no
    /// filter, as tab-separated text; with none selected, the cursor's row.
    fn copy_rows(&mut self) {
        let rows = self.picked_rows();
        let count = rows.len();
        self.copied =
            Some(vix_data_grid::tsv(rows.into_iter().map(|r| {
                r.iter().map(|c| Cow::Borrowed(c.as_str())).collect()
            })));
        self.status = Some(vix_data_grid::copied(GridCommand::CopyRows, count));
    }

    /// The selected rows (hidden ones too), in the order shown with no
    /// filter; with none selected, the cursor's row.
    pub(crate) fn picked_rows(&self) -> Vec<&Vec<String>> {
        let selection = self.view.selection();
        if selection.is_empty() {
            self.stored(self.row)
                .and_then(|s| self.rows.get(s))
                .into_iter()
                .collect()
        } else {
            let data = self.rows.get(1..).unwrap_or_default();
            let mut order: Vec<usize> = (0..data.len()).collect();
            vix_data_grid::sort_rows_by(&mut order, &self.sorts, |r, c| {
                Cow::Borrowed(
                    data.get(r)
                        .and_then(|row| row.get(c))
                        .map_or("", String::as_str),
                )
            });
            order
                .into_iter()
                .filter(|&n| {
                    add_or(n, 1, usize::MAX) < self.ids.len()
                        && self
                            .ids
                            .get(add_or(n, 1, usize::MAX))
                            .is_some_and(|id| selection.contains(*id))
                })
                .filter_map(|n| data.get(n))
                .collect()
        }
    }

    /// Select every shown row, or clear them when all are selected.
    fn toggle_all(&mut self) {
        let visible = self.visible_ids();
        self.view.selection_mut().toggle_all(&visible);
    }

    /// The id of shown data row `n`.
    pub(crate) fn shown_id(&self, n: usize) -> Option<RowId> {
        let stored = self.order.get(n)?.checked_add(1)?;
        self.ids.get(stored).copied()
    }

    /// The ids of the shown data rows, in order.
    pub(crate) fn visible_ids(&self) -> Vec<RowId> {
        (0..self.order.len())
            .filter_map(|n| self.shown_id(n))
            .collect()
    }

    /// How many rows are selected, for the status line's "N of M selected".
    #[must_use]
    pub fn selection_count(&self) -> SelectionCount {
        self.view.selection().count(&self.visible_ids())
    }

    /// The summary of the selected rows' cells in the cursor's column
    /// (T1180), rows the filter hides included; `None` with none selected.
    /// It reads the cells again only after a change.
    pub fn selection_summary(&mut self) -> Option<Summary> {
        let Grid {
            view,
            rows,
            ids,
            col,
            revision,
            ..
        } = self;
        view.selection_summary(*revision, *col, |selection, tally| {
            // Row 0 is the header.
            for (row, id) in rows.iter().zip(ids.iter()).skip(1) {
                if selection.contains(*id) {
                    tally.add(row.get(*col).map_or("", String::as_str));
                }
            }
        })
        .cloned()
    }

    /// Toggle the selection of shown data row `n` (a click on its box).
    pub fn toggle_row(&mut self, n: usize) {
        if let Some(id) = self.shown_id(n) {
            self.view.selection_mut().toggle(id);
        }
    }

    /// Select every shown row, or clear them (a click on the header's box).
    pub fn toggle_all_rows(&mut self) {
        self.toggle_all();
    }

    /// What the checkbox column the last frame drew has at `(x, y)`.
    #[must_use]
    pub fn check_hit(&self, x: u16, y: u16) -> Option<vix_data_grid::CheckHit> {
        self.view.check_hit(x, y)
    }

    /// Take the text the last copy key put up, for the host's clipboard.
    pub fn take_copy(&mut self) -> Option<String> {
        self.copied.take()
    }

    /// Take the status-line note the last key left, if any.
    pub fn take_status(&mut self) -> Option<String> {
        self.status.take()
    }
}
