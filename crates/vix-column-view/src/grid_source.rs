//! Column View as the shared grid view shows it (`vix-data-grid`, T1029):
//! one row per headline, one column per `COLUMNS` entry.

use std::borrow::Cow;

use vix_data_grid::{
    Buffer, ColumnWidth, Cursor, CursorRow, GridSource, Look, Rect, RowId, SortMark, View,
};

use crate::ColumnView;

impl ColumnView {
    /// The grid view: scroll offsets, column widths, and the rows and columns
    /// the last frame drew.
    #[must_use]
    pub fn view(&self) -> &View {
        &self.view
    }

    /// A number bumped whenever the display table is rebuilt.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Draw the view (header, then the visible rows) into `area` of `buf`,
    /// bringing the selected field into view; the horizontal scroll is
    /// remembered between frames (T1029).
    pub fn draw(&mut self, look: &Look, area: Rect, buf: &mut Buffer) {
        let mut view = std::mem::take(&mut self.view);
        view.render(&*self, look, area, buf);
        self.view = view;
    }
}

/// The view as `vix-data-grid` shows it: one row per headline, one column
/// per `COLUMNS` entry, headed by its title or property.
impl GridSource for ColumnView {
    fn row_count(&self) -> usize {
        self.grid.order.len()
    }

    fn col_count(&self) -> usize {
        self.spec.columns.len()
    }

    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Borrowed(
            self.spec
                .columns
                .get(col)
                .map_or("", |def| def.title.as_deref().unwrap_or(&def.property)),
        )
    }

    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        Cow::Borrowed(ColumnView::cell(self, row, col))
    }

    fn editable(&self) -> bool {
        true
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor {
            row: CursorRow::Data(self.row),
            col: self.col,
        })
    }

    fn edit_buffer(&self) -> Option<&str> {
        self.is_editing().then_some(self.edit_buf.as_str())
    }

    fn sort(&self) -> Option<SortMark> {
        self.grid.sort
    }

    fn checkboxes(&self) -> bool {
        self.grid.checkboxes
    }

    /// A row's id is its place in the outline's table, which a sort or a
    /// filter never changes.
    fn row_id(&self, row: usize) -> RowId {
        self.grid
            .order
            .get(row)
            .and_then(|r| RowId::try_from(*r).ok())
            .unwrap_or(RowId::MAX)
    }

    /// The declared width (`%25ITEM`) or a measured one, held to 3..=40, plus
    /// the column's `<`/`>` adjustment.
    fn column_width(&self, col: usize) -> ColumnWidth {
        ColumnWidth {
            fixed: self
                .spec
                .columns
                .get(col)
                .and_then(|def| def.width)
                .map(usize::from),
            delta: self.width_overrides.get(col).copied().unwrap_or(0),
            ..ColumnWidth::auto(3, 40)
        }
    }
}
