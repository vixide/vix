//! The Table Editor as the shared grid view shows it (`vix-data-grid`,
//! T1029): its first row is the header, the rest are data rows.

use std::borrow::Cow;

use vix_data_grid::{Buffer, Cursor, CursorRow, GridSource, Look, Rect, RowId, SortMark, View};

use crate::Grid;

impl Grid {
    /// Record a change: unsaved, and a new revision for the view. A revision
    /// counter past `u64::MAX` starts again at 0 (TABLE-F2): only equality
    /// with the view's last revision matters.
    pub(crate) fn changed(&mut self) {
        self.dirty = true;
        self.bump();
    }

    /// A new revision, without an unsaved change (a filter shows other rows).
    pub(crate) fn bump(&mut self) {
        self.revision = self.revision.checked_add(1).unwrap_or(0);
    }

    /// The grid view: scroll offsets, column widths, and the rows and columns
    /// the last frame drew.
    #[must_use]
    pub fn view(&self) -> &View {
        &self.view
    }

    /// A number bumped on every change to a cell, row or column.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Draw the grid (pinned header, then the visible rows) into `area` of
    /// `buf`, bringing the cursor into view (T1029).
    pub fn draw(&mut self, look: &Look, area: Rect, buf: &mut Buffer) {
        let mut view = std::mem::take(&mut self.view);
        view.render(&*self, look, area, buf);
        self.view = view;
    }
}

/// The grid as `vix-data-grid` shows it: the first row is the header, the
/// data rows are the rest, filtered and sorted. (The inherent `row_count`
/// and `cell` count the header as row 0; these trait methods do not.)
impl GridSource for Grid {
    fn row_count(&self) -> usize {
        self.order.len()
    }

    fn col_count(&self) -> usize {
        Grid::col_count(self)
    }

    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Borrowed(Grid::cell(self, 0, col))
    }

    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        match row.checked_add(1) {
            Some(r) => Cow::Borrowed(Grid::cell(self, r, col)),
            None => Cow::Borrowed(""),
        }
    }

    fn editable(&self) -> bool {
        true
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn cursor(&self) -> Option<Cursor> {
        let row = match self.row.checked_sub(1) {
            Some(r) => CursorRow::Data(r),
            None => CursorRow::Header,
        };
        Some(Cursor { row, col: self.col })
    }

    fn edit_buffer(&self) -> Option<&str> {
        self.is_editing().then_some(self.edit_buf.as_str())
    }

    fn sort(&self) -> Option<SortMark> {
        self.sorts.first().copied()
    }

    fn sort_keys(&self) -> Vec<SortMark> {
        self.sorts.clone()
    }

    /// The Table Editor always draws the checkbox column (T1031).
    fn checkboxes(&self) -> bool {
        true
    }

    fn row_id(&self, row: usize) -> RowId {
        self.shown_id(row).unwrap_or(RowId::MAX)
    }
}
