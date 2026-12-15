//! Column View as the shared grid view shows it (`vix-data-grid`, T1029):
//! one row per headline, one column per `COLUMNS` entry.

use std::borrow::Cow;

use vix_data_grid::{
    Buffer, ColumnWidth, Cursor, CursorRow, GridControl, GridSource, Look, Rect, RowId, SortMark,
    Surface, View,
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
        self.grid.sorts.first().copied()
    }

    fn sort_keys(&self) -> Vec<SortMark> {
        self.grid.sorts.clone()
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
    /// the column's `<`/`>` (or dragged, T1034) adjustment; a widening
    /// lifts the 40 by as much, so a width set by hand has no maximum.
    fn column_width(&self, col: usize) -> ColumnWidth {
        let delta = self.width_overrides.get(col).copied().unwrap_or(0);
        let lift = usize::try_from(delta).unwrap_or(0);
        ColumnWidth {
            fixed: self
                .spec
                .columns
                .get(col)
                .and_then(|def| def.width)
                .map(usize::from),
            delta,
            ..ColumnWidth::auto(3, crate::add_or(40, lift, usize::MAX))
        }
    }
}

/// Column View under the pointer and the context menu (T1032 to T1034):
/// its rows are Org headlines, so it neither deletes nor duplicates them,
/// and its widths set by hand are its `width_overrides`.
impl GridControl for ColumnView {
    fn surface(&self) -> Surface {
        Surface::ColumnView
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
        (self.row < self.grid.order.len()).then_some(self.row)
    }

    fn set_cursor_row(&mut self, row: usize) {
        self.row = row.min(self.grid.order.len().checked_sub(1).unwrap_or(row));
    }

    fn selectable(&self) -> bool {
        self.grid.checkboxes
    }

    fn sort_by(&mut self, col: usize, add: bool) -> Option<String> {
        self.sort_column(col, add);
        None
    }

    fn headers(&self) -> Vec<String> {
        (0..self.spec.columns.len())
            .map(|c| GridSource::header(self, c).into_owned())
            .collect()
    }

    fn action_rows(&self) -> Vec<Vec<String>> {
        let selection = self.view.selection();
        if selection.is_empty() {
            return self
                .shown_row()
                .map(|r| r.values.clone())
                .into_iter()
                .collect();
        }
        let shown = self.grid.order.iter().copied();
        let hidden = (0..self.rows.len()).filter(|r| !self.grid.order.contains(r));
        shown
            .chain(hidden)
            .filter(|r| RowId::try_from(*r).is_ok_and(|id| selection.contains(id)))
            .filter_map(|r| self.rows.get(r).map(|row| row.values.clone()))
            .collect()
    }

    /// Column View keeps its `width_overrides` adjustments.
    fn kept_widths(&self) -> Vec<i64> {
        self.width_overrides.iter().map(|w| i64::from(*w)).collect()
    }

    /// Kept adjustments apply when the column count still matches.
    fn keep_widths(&mut self, widths: &[i64]) {
        if widths.len() == self.width_overrides.len() {
            for (w, kept) in self.width_overrides.iter_mut().zip(widths) {
                *w = i32::try_from(*kept).unwrap_or(0);
            }
        }
    }

    /// The width becomes `width` (at least 3) by moving the column's
    /// `width_overrides` adjustment by the difference from its drawn width.
    fn set_column_width(&mut self, col: usize, width: usize) {
        let drawn = self.view.widths().get(col).copied().unwrap_or(width);
        let width = width.max(vix_data_grid::MIN_HAND_WIDTH);
        let by = match width.checked_sub(drawn) {
            Some(more) => i32::try_from(more).unwrap_or(i32::MAX),
            None => drawn
                .checked_sub(width)
                .and_then(|less| i32::try_from(less).ok())
                .map_or(i32::MIN, i32::wrapping_neg),
        };
        if let Some(w) = self.width_overrides.get_mut(col) {
            *w = w.checked_add(by).unwrap_or(*w);
        }
    }
}
