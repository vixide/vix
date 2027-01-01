//! The keys every grid shares (`vix_data_grid::KEYS`, T1030) and row
//! selection (T1031), as Column View does them: a filter and a sort change
//! which headlines are shown and in what order, never the outline.

use std::borrow::Cow;

use vix_data_grid::{GridCommand, Refusal, RowId, SelectionCount, SortMark, Summary};
use vix_input::{KeyCode, KeyEvent};
use vix_org::ColumnRow;

use crate::{ColumnView, Mode, sub_or};

/// What Column View shows of its rows (T1030, T1031).
#[derive(Debug, Clone, Default)]
pub(crate) struct Shown {
    /// The rows shown, in order: indices into `ColumnView::rows`.
    pub(crate) order: Vec<usize>,
    /// The filter typed after `/`; also what `n` and `N` find.
    pub(crate) filter: String,
    /// The sort keys shown, first deciding first (T1034).
    pub(crate) sorts: Vec<SortMark>,
    /// Whether the checkbox column is drawn (off unless the host's setting
    /// turns it on).
    pub(crate) checkboxes: bool,
    /// Text the last copy key put up for the host's clipboard.
    pub(crate) copied: Option<String>,
}

impl Shown {
    /// All of `count` rows, in outline order.
    pub(crate) fn all(count: usize) -> Self {
        Shown {
            order: (0..count).collect(),
            ..Shown::default()
        }
    }
}

impl ColumnView {
    /// The row the cursor is on.
    pub(crate) fn shown_row(&self) -> Option<&ColumnRow> {
        self.rows.get(*self.grid.order.get(self.row)?)
    }

    /// Put the cursor on the row at index `stored` when it is shown.
    pub(crate) fn follow(&mut self, stored: usize) {
        if let Some(pos) = vix_data_grid::position_of(&self.grid.order, stored) {
            self.row = pos;
        }
    }

    /// Show the rows the filter keeps in the sort's order after the table
    /// changed, the cursor staying on the row at index `keep` when shown.
    pub(crate) fn reorder(&mut self, keep: Option<usize>) {
        let cols = self.spec.columns.len();
        self.grid.sorts.retain(|s| s.col < cols);
        let rows = &self.rows;
        self.grid.order = vix_data_grid::visible_rows_by(
            rows.len(),
            cols,
            &self.grid.filter,
            &self.grid.sorts,
            |r, c| {
                Cow::Borrowed(
                    rows.get(r)
                        .and_then(|row| row.values.get(c))
                        .map_or("", String::as_str),
                )
            },
        );
        let count = RowId::try_from(rows.len()).unwrap_or(RowId::MAX);
        self.view.selection_mut().retain(|id| id < count);
        // A counter past `u64::MAX` starts again at 0 (COLUMN-F2): only
        // equality with the view's last revision matters.
        self.revision = self.revision.checked_add(1).unwrap_or(0);
        if let Some(keep) = keep {
            self.follow(keep);
        }
        self.row = self.row.min(sub_or(self.grid.order.len(), 1, 0));
        self.col = self.col.min(sub_or(cols, 1, 0));
    }

    /// Do a command from the shared key table.
    pub(crate) fn grid_command(&mut self, command: GridCommand) {
        let page = self.view.visible_rows().len().max(1);
        let at = (self.row, self.col);
        let size = (self.grid.order.len(), self.spec.columns.len());
        if command.is_extend() {
            if let Some((row, _)) = vix_data_grid::moved(command, at, size, page) {
                let from = self.row;
                vix_data_grid::extend_by_key(self, from, row);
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
            GridCommand::FitColumn => vix_data_grid::GridControl::fit_column(self, self.col),
            GridCommand::Filter => {
                self.mode = Mode::Filter;
                self.grid.filter.clear();
                self.refilter();
            }
            GridCommand::FindNext => self.find(true),
            GridCommand::FindPrevious => self.find(false),
            GridCommand::Widen => self.widen(),
            GridCommand::Narrow => self.narrow(),
            GridCommand::CopyCell | GridCommand::CopyRows => self.copy(command),
            GridCommand::ToggleRow | GridCommand::ToggleAll if !self.grid.checkboxes => {
                self.status_message = Some(vix_data_grid::refused(Refusal::NoSelection));
            }
            GridCommand::ToggleRow => self.toggle_row(self.row),
            GridCommand::ToggleAll => self.toggle_all_rows(),
            _ => {}
        }
    }

    /// Cycle the sort on column `col`, or with `add` add it as a further
    /// key (T1034), the cursor staying on its row.
    pub(crate) fn sort_column(&mut self, col: usize, add: bool) {
        let keep = self.grid.order.get(self.row).copied();
        self.col = col.min(sub_or(self.spec.columns.len(), 1, 0));
        self.grid.sorts = if add {
            vix_data_grid::add_sort_key(&self.grid.sorts, self.col)
        } else {
            vix_data_grid::cycle_sort_keys(&self.grid.sorts, self.col)
        };
        self.reorder(keep);
    }

    /// A key while the filter is typed: each keystroke filters again; Enter
    /// keeps the filter, Esc clears it.
    pub(crate) fn filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.mode = Mode::Normal,
            KeyCode::Esc => {
                self.grid.filter.clear();
                self.mode = Mode::Normal;
                self.refilter();
            }
            KeyCode::Backspace => {
                self.grid.filter.pop();
                self.refilter();
            }
            KeyCode::Char(c) => {
                self.grid.filter.push(c);
                self.refilter();
            }
            _ => {}
        }
    }

    /// Filter again, keeping the cursor's row when it is still shown.
    fn refilter(&mut self) {
        let keep = self.grid.order.get(self.row).copied();
        self.reorder(keep);
    }

    /// Move to the next (or previous) shown cell containing the filter text.
    fn find(&mut self, forward: bool) {
        if self.grid.filter.is_empty() {
            self.status_message = Some(vix_data_grid::refused(Refusal::NoQuery));
            return;
        }
        let size = (self.grid.order.len(), self.spec.columns.len());
        let at = (self.row, self.col);
        let found = vix_data_grid::find(size, at, forward, &self.grid.filter, |r, c| {
            Cow::Borrowed(self.cell(r, c))
        });
        match found {
            Some((row, col)) => (self.row, self.col) = (row, col),
            None => {
                self.status_message = Some(vix_data_grid::not_found(&self.grid.filter));
            }
        }
    }

    /// Copy the cursor's cell, or the selected rows (in the order shown,
    /// hidden ones last; the cursor's row when none is selected) as
    /// tab-separated text.
    fn copy(&mut self, command: GridCommand) {
        if self.shown_row().is_none() {
            self.status_message = Some(vix_data_grid::refused(Refusal::NothingToCopy));
            return;
        }
        let rows: Vec<&ColumnRow> = if command == GridCommand::CopyCell {
            self.grid.copied = Some(self.cell(self.row, self.col).to_string());
            self.status_message = Some(vix_data_grid::copied(command, 1));
            return;
        } else if self.view.selection().is_empty() {
            self.shown_row().into_iter().collect()
        } else {
            let selection = self.view.selection();
            let shown = self.grid.order.iter().copied();
            let hidden = (0..self.rows.len()).filter(|r| !self.grid.order.contains(r));
            shown
                .chain(hidden)
                .filter(|r| RowId::try_from(*r).is_ok_and(|id| selection.contains(id)))
                .filter_map(|r| self.rows.get(r))
                .collect()
        };
        let count = rows.len();
        self.grid.copied =
            Some(vix_data_grid::tsv(rows.into_iter().map(|r| {
                r.values.iter().map(|v| Cow::Borrowed(v.as_str())).collect()
            })));
        self.status_message = Some(vix_data_grid::copied(command, count));
    }

    /// The ids of the shown rows, in order (a row's id is its place in the
    /// outline's table).
    pub(crate) fn visible_ids(&self) -> Vec<RowId> {
        self.grid
            .order
            .iter()
            .filter_map(|r| RowId::try_from(*r).ok())
            .collect()
    }

    /// Draw the checkbox column, so rows can be selected (the host's
    /// setting; off by default in Column View, T1031).
    pub fn set_checkboxes(&mut self, on: bool) {
        self.grid.checkboxes = on;
    }

    /// Whether the checkbox column is drawn.
    #[must_use]
    pub fn checkboxes(&self) -> bool {
        self.grid.checkboxes
    }

    /// The filter text: what `/` is typing, or typed.
    #[must_use]
    pub fn filter(&self) -> &str {
        &self.grid.filter
    }

    /// Whether the filter is being typed.
    #[must_use]
    pub fn is_filtering(&self) -> bool {
        self.mode == Mode::Filter
    }

    /// How many rows are selected, for the status line.
    #[must_use]
    pub fn selection_count(&self) -> SelectionCount {
        self.view.selection().count(&self.visible_ids())
    }

    /// The summary of the selected rows' cells in the cursor's column
    /// (T1180), rows the filter hides included; `None` with none selected.
    /// It reads the cells again only after a change.
    pub fn selection_summary(&mut self) -> Option<Summary> {
        let (rows, col, revision) = (&self.rows, self.col, self.revision);
        self.view
            .selection_summary(revision, col, |selection, tally| {
                for (id, row) in (0..).zip(rows) {
                    if selection.contains(id) {
                        tally.add(row.values.get(col).map_or("", String::as_str));
                    }
                }
            })
            .cloned()
    }

    /// Toggle the selection of shown row `n` (Space, or a click on its box).
    pub fn toggle_row(&mut self, n: usize) {
        if let Some(id) = self
            .grid
            .order
            .get(n)
            .and_then(|r| RowId::try_from(*r).ok())
        {
            self.view.selection_mut().toggle(id);
        }
    }

    /// Select every shown row, or clear them (Ctrl+A, or the header's box).
    pub fn toggle_all_rows(&mut self) {
        let visible = self.visible_ids();
        self.view.selection_mut().toggle_all(&visible);
    }

    /// What the checkbox column the last frame drew has at `(x, y)`.
    #[must_use]
    pub fn check_hit(&self, x: u16, y: u16) -> Option<vix_data_grid::CheckHit> {
        self.view.check_hit(x, y)
    }

    /// Take the text the last copy key put up, for the host's clipboard.
    pub fn take_copy(&mut self) -> Option<String> {
        self.grid.copied.take()
    }
}
