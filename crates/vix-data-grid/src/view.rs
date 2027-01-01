//! [`View`]: the remembered scroll offsets, the width cache, the visible
//! rows and columns, and drawing.

use std::borrow::Cow;
use std::ops::Range;

use crate::summary::{Cache, Summary, Tally};
use crate::{
    Buffer, CheckGlyphs, ColumnWidth, Cursor, CursorRow, GridSource, HeaderCheck, Highlight, Look,
    Rect, RowId, SAMPLE_ROWS, SORT_ASCENDING, SORT_DESCENDING, Selection, SortMark, Style, add_or,
    display_width, fit, sub_or,
};

mod hits;

pub use hits::{Gesture, HeaderHit, MIN_HAND_WIDTH};

/// Where a click on the checkbox column landed (T1031).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CheckHit {
    /// The header's box: select or clear every visible row.
    Header,
    /// Shown row `n`'s box.
    Row(usize),
}

/// What a grid shows and where: kept beside the grid between frames.
///
/// The scroll offsets are remembered, so a grid scrolled sideways stays
/// scrolled until the cursor leaves the visible columns. The width cache is
/// keyed on the grid's [`GridSource::revision`].
#[derive(Debug, Clone, Default)]
pub struct View {
    /// First visible data row.
    row_scroll: usize,
    /// First visible column.
    col_scroll: usize,
    /// The widest cell measured per column since the last revision.
    measured: Vec<usize>,
    /// The revision `measured` was sampled at; `None` before the first frame.
    revision: Option<u64>,
    /// The widths the last frame drew, per column.
    widths: Vec<usize>,
    /// The columns the last frame drew.
    visible_cols: Vec<usize>,
    /// The data rows the last frame drew.
    visible_rows: Range<usize>,
    /// The selected rows (T1031), apart from the grid's cursor.
    selection: Selection,
    /// The selection's summaries worked out so far (T1180).
    summaries: Cache,
    /// Columns added to (or taken from) each column's width by the shared
    /// widen and narrow keys (T1030).
    adjust: Vec<i32>,
    /// Where the last frame drew the checkbox column, header line included.
    check_area: Option<Rect>,
    /// How the checkbox column draws its boxes.
    glyphs: CheckGlyphs,
    /// Widths set by hand (a border dragged or a fit, T1034): held to at
    /// least [`MIN_HAND_WIDTH`], with no maximum, in place of the band.
    hand: Vec<Option<usize>>,
    /// Where the selection extends from (Shift+click, Shift+arrows, T1032).
    anchor: Option<RowId>,
    /// The last frame's geometry, for the pointer (T1032, T1034).
    geometry: hits::Geometry,
}

impl View {
    /// Choose how the checkbox column draws its boxes (T1031): brackets,
    /// the default, or one-column ballot boxes for a font that has them.
    pub fn set_check_glyphs(&mut self, glyphs: CheckGlyphs) {
        self.glyphs = glyphs;
    }

    /// How the checkbox column draws its boxes.
    #[must_use]
    pub fn check_glyphs(&self) -> CheckGlyphs {
        self.glyphs
    }

    /// A view at the top-left corner with nothing measured yet.
    #[must_use]
    pub fn new() -> Self {
        View::default()
    }

    /// The first visible data row.
    #[must_use]
    pub fn row_scroll(&self) -> usize {
        self.row_scroll
    }

    /// The first visible column.
    #[must_use]
    pub fn col_scroll(&self) -> usize {
        self.col_scroll
    }

    /// Scroll so data row `row` is the first shown (the next frame still
    /// brings the cursor into view).
    pub fn set_row_scroll(&mut self, row: usize) {
        self.row_scroll = row;
    }

    /// Scroll so column `col` is the first shown (the next frame still brings
    /// the cursor's column into view).
    pub fn set_col_scroll(&mut self, col: usize) {
        self.col_scroll = col;
    }

    /// The column widths the last frame drew (empty before the first frame).
    #[must_use]
    pub fn widths(&self) -> &[usize] {
        &self.widths
    }

    /// The columns the last frame drew, left to right.
    #[must_use]
    pub fn visible_cols(&self) -> &[usize] {
        &self.visible_cols
    }

    /// The data rows the last frame drew.
    #[must_use]
    pub fn visible_rows(&self) -> Range<usize> {
        self.visible_rows.clone()
    }

    /// The selected rows (T1031).
    #[must_use]
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The selected rows, to change them.
    pub fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    /// The summary of the selected rows' cells in column `col` (T1180), or
    /// `None` with no row selected. `read` adds each selected row's cell to
    /// the tally, rows a filter hides included; it runs only when
    /// `revision` (which must change whenever a cell does), the selection or
    /// the column has not been summarized before, so a frame can ask every
    /// time.
    pub fn selection_summary(
        &mut self,
        revision: u64,
        col: usize,
        read: impl FnOnce(&Selection, &mut Tally),
    ) -> Option<&Summary> {
        self.summaries.summary(&self.selection, revision, col, read)
    }

    /// Widen column `col` by `by` columns (narrow it when negative); the
    /// result is still held to the column's band (GRID-F2), or, for a width
    /// set by hand (T1034), to at least [`MIN_HAND_WIDTH`]. An adjustment
    /// past `i32`'s range stays where it was.
    pub fn adjust_width(&mut self, col: usize, by: i32) {
        if let Some(Some(w)) = self.hand.get(col).copied() {
            let magnitude = usize::try_from(by.unsigned_abs()).unwrap_or(usize::MAX);
            let next = if by >= 0 {
                add_or(w, magnitude, w)
            } else {
                sub_or(w, magnitude, MIN_HAND_WIDTH)
            };
            self.set_width(col, next);
            return;
        }
        if self.adjust.len() <= col {
            self.adjust.resize(add_or(col, 1, col), 0);
        }
        if let Some(a) = self.adjust.get_mut(col) {
            *a = a.checked_add(by).unwrap_or(*a);
        }
    }

    /// The adjustment the widen and narrow keys made to column `col`.
    #[must_use]
    pub fn width_adjustment(&self, col: usize) -> i32 {
        self.adjust.get(col).copied().unwrap_or(0)
    }

    /// What a click at `(x, y)` hits in the checkbox column the last frame
    /// drew: the header's box, a shown row's box, or nothing.
    #[must_use]
    pub fn check_hit(&self, x: u16, y: u16) -> Option<CheckHit> {
        let area = self.check_area?;
        if x < area.x || x >= area.right() || y < area.y || y >= area.bottom() {
            return None;
        }
        let line = usize::from(y.checked_sub(area.y)?);
        match line.checked_sub(1) {
            None => Some(CheckHit::Header),
            Some(n) => {
                let row = self.visible_rows.start.checked_add(n)?;
                self.visible_rows
                    .contains(&row)
                    .then_some(CheckHit::Row(row))
            }
        }
    }

    /// Forget the measured widths, so the next frame samples them again.
    pub fn invalidate(&mut self) {
        self.revision = None;
        self.measured.clear();
    }

    /// Move the vertical scroll so data row `cursor` is inside a window of
    /// `height` rows (at least one) over `count` rows, never scrolling past
    /// the last full window.
    pub fn follow_row(&mut self, cursor: usize, height: usize, count: usize) {
        let height = height.max(1);
        if count == 0 {
            self.row_scroll = 0;
            return;
        }
        if cursor < self.row_scroll {
            self.row_scroll = cursor;
        } else if cursor >= add_or(self.row_scroll, height, usize::MAX) {
            self.row_scroll = sub_or(add_or(cursor, 1, usize::MAX), height, 0);
        }
        self.clamp_rows(height, count);
    }

    /// Keep the vertical scroll within the last full window of `height` rows.
    fn clamp_rows(&mut self, height: usize, count: usize) {
        self.row_scroll = self.row_scroll.min(sub_or(count, height.max(1), 0));
    }

    /// Re-sample the widths when the grid's revision or column count changed:
    /// the first [`SAMPLE_ROWS`] rows, read once.
    fn refresh<S: GridSource + ?Sized>(&mut self, source: &S) {
        let cols = source.col_count();
        let revision = source.revision();
        if self.revision == Some(revision) && self.measured.len() == cols {
            return;
        }
        self.measured = vec![0; cols];
        self.revision = Some(revision);
        for row in 0..source.row_count().min(SAMPLE_ROWS) {
            for col in 0..cols {
                self.widen(col, display_width(&source.cell(row, col)));
            }
        }
    }

    /// Widen column `col`'s measured width to at least `width`.
    fn widen(&mut self, col: usize, width: usize) {
        if let Some(w) = self.measured.get_mut(col) {
            *w = (*w).max(width);
        }
    }

    /// The drawn width of column `col` from its rule and the widest cell or
    /// header seen (GRID-F2).
    fn width_of(&self, col: usize, rule: ColumnWidth, header: usize) -> usize {
        if let Some(Some(w)) = self.hand.get(col) {
            return (*w).max(MIN_HAND_WIDTH);
        }
        let rule = ColumnWidth {
            delta: rule
                .delta
                .checked_add(self.width_adjustment(col))
                .unwrap_or(rule.delta),
            ..rule
        };
        let base = rule.fixed.unwrap_or_else(|| {
            self.measured
                .get(col)
                .copied()
                .unwrap_or(0)
                .max(header)
                .min(rule.max)
                .max(rule.min)
        });
        let magnitude = usize::try_from(rule.delta.unsigned_abs()).unwrap_or(usize::MAX);
        let adjusted = if rule.delta >= 0 {
            add_or(base, magnitude, rule.max)
        } else {
            sub_or(base, magnitude, rule.min)
        };
        adjusted.min(rule.max).max(rule.min)
    }

    /// Width of column `c` plus its one-column gap.
    fn span(&self, col: usize) -> usize {
        add_or(self.widths.get(col).copied().unwrap_or(1), 1, usize::MAX)
    }

    /// Move the horizontal scroll so column `cursor` is visible in `avail`
    /// columns: left when it is before the first, right until it fits.
    fn follow_col(&mut self, cursor: usize, avail: usize) {
        if cursor < self.col_scroll {
            self.col_scroll = cursor;
        }
        while self.col_scroll < cursor {
            let used = (self.col_scroll..=cursor)
                .try_fold(0usize, |acc, c| acc.checked_add(self.span(c)))
                .unwrap_or(usize::MAX);
            if used <= avail {
                break;
            }
            self.col_scroll = add_or(self.col_scroll, 1, cursor);
        }
    }

    /// The columns that fit in `avail` from the scroll offset (always at least
    /// one when there is one).
    fn fit_cols(&self, avail: usize, cols: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut used = 0usize;
        for c in self.col_scroll..cols {
            let need = add_or(used, self.span(c), usize::MAX);
            if need > avail && !out.is_empty() {
                break;
            }
            used = need;
            out.push(c);
            if used >= avail {
                break;
            }
        }
        out
    }

    /// Lay the grid out for `area` (header on its first line, rows below) and
    /// draw it into `buf`.
    ///
    /// Reads the header, the visible rows, and on a new revision the first
    /// [`SAMPLE_ROWS`] rows; brings the cursor into view; widens columns for
    /// the rows on screen; remembers the offsets, widths and visible rows and
    /// columns for the host (scrollbar, hit-testing).
    pub fn render<S: GridSource + ?Sized>(
        &mut self,
        source: &S,
        look: &Look,
        area: Rect,
        buf: &mut Buffer,
    ) {
        let rows = source.row_count();
        let cols = source.col_count();
        self.refresh(source);
        let body = sub_or(usize::from(area.height), 1, 0);
        let cursor = source.cursor();
        match cursor {
            Some(Cursor {
                row: CursorRow::Data(r),
                ..
            }) => self.follow_row(r.min(sub_or(rows, 1, 0)), body, rows),
            _ => self.clamp_rows(body, rows),
        }
        let end = add_or(self.row_scroll, body, usize::MAX).min(rows);
        self.visible_rows = self.row_scroll..end.max(self.row_scroll);
        let frame = area;
        let area = self.checks(source, look, area, buf);
        // Each visible cell is read once, for measuring and for drawing.
        let cells: Vec<Vec<Cow<'_, str>>> = self
            .visible_rows
            .clone()
            .map(|r| (0..cols).map(|c| source.cell(r, c)).collect())
            .collect();
        for row in &cells {
            for (c, text) in row.iter().enumerate() {
                self.widen(c, display_width(text));
            }
        }
        let keys = source.sort_keys();
        let headers: Vec<String> = (0..cols)
            .map(|c| header_text(&source.header(c), c, &keys))
            .collect();
        self.widths = headers
            .iter()
            .enumerate()
            .map(|(c, h)| self.width_of(c, source.column_width(c), display_width(h)))
            .collect();
        let avail = usize::from(area.width);
        if let Some(cur) = cursor {
            self.follow_col(cur.col.min(sub_or(cols, 1, 0)), avail);
        }
        self.col_scroll = self.col_scroll.min(sub_or(cols, 1, 0));
        self.visible_cols = self.fit_cols(avail, cols);
        self.geometry = hits::Geometry::new(
            frame,
            area,
            &self.visible_cols,
            &self.widths,
            headers.iter().map(|h| display_width(h)).collect(),
        );
        if area.height == 0 || area.width == 0 {
            return;
        }
        let painter = Painter {
            source,
            look,
            cursor,
            widths: &self.widths,
            cols: &self.visible_cols,
            area,
        };
        painter.header(buf, &headers);
        let Some(first_line) = area.y.checked_add(1) else {
            return;
        };
        let lines = first_line..area.bottom();
        for ((r, row), y) in self.visible_rows.clone().zip(&cells).zip(lines) {
            painter.row(buf, r, row, y);
        }
    }
}

impl View {
    /// Draw the checkbox column at the left of `area` when the grid has one
    /// (T1031): the header's box for the visible rows, then each shown row's
    /// box. Returns the area left for the columns.
    fn checks<S: GridSource + ?Sized>(
        &mut self,
        source: &S,
        look: &Look,
        area: Rect,
        buf: &mut Buffer,
    ) -> Rect {
        self.check_area = None;
        let width = self.glyphs.width();
        let Ok(span) = u16::try_from(add_or(width, 1, usize::MAX)) else {
            return area;
        };
        if !source.checkboxes() || area.height == 0 {
            return area;
        }
        let (Some(rest), Some(x)) = (
            area.width.checked_sub(span).filter(|w| *w > 0),
            area.x.checked_add(span),
        ) else {
            return area;
        };
        let rows = source.row_count();
        let header = self.selection.header((0..rows).map(|r| source.row_id(r)));
        buf.set_stringn(
            area.x,
            area.y,
            self.glyphs.glyph(header),
            width,
            look.header,
        );
        let lines = area.y.checked_add(1).map_or(0..0, |top| top..area.bottom());
        for (row, y) in self.visible_rows.clone().zip(lines) {
            let state = if self.selection.contains(source.row_id(row)) {
                HeaderCheck::Checked
            } else {
                HeaderCheck::Empty
            };
            buf.set_stringn(area.x, y, self.glyphs.glyph(state), width, look.base);
        }
        self.check_area = Some(Rect {
            width: span,
            ..area
        });
        Rect {
            x,
            width: rest,
            ..area
        }
    }
}

/// The header text of column `col`, with the sort marker in front; with
/// several sort keys the marker is numbered by the key's place (T1034).
fn header_text(name: &str, col: usize, keys: &[SortMark]) -> String {
    let Some((at, key)) = keys.iter().enumerate().find(|(_, k)| k.col == col) else {
        return name.to_string();
    };
    let marker = if key.ascending {
        SORT_ASCENDING
    } else {
        SORT_DESCENDING
    };
    if keys.len() > 1 {
        format!("{marker}{}{name}", add_or(at, 1, at))
    } else {
        format!("{marker}{name}")
    }
}

/// One frame's drawing: what is visible, and the cursor and styles.
struct Painter<'a, S: GridSource + ?Sized> {
    /// The grid.
    source: &'a S,
    /// The host's styles.
    look: &'a Look,
    /// The grid's cursor.
    cursor: Option<Cursor>,
    /// Width per column.
    widths: &'a [usize],
    /// The visible columns.
    cols: &'a [usize],
    /// Where the grid is drawn.
    area: Rect,
}

impl<S: GridSource + ?Sized> Painter<'_, S> {
    /// Whether the cursor sits on header cell `col` (Cell) or in column `col` (Row).
    fn header_selected(&self, col: usize) -> bool {
        match (self.look.highlight, self.cursor) {
            (Highlight::Cell, Some(cur)) => cur.row == CursorRow::Header && cur.col == col,
            (Highlight::Row, Some(cur)) => cur.col == col,
            _ => false,
        }
    }

    /// Whether the cursor highlights data cell `(row, col)`.
    fn cell_selected(&self, row: usize, col: usize) -> bool {
        match (self.look.highlight, self.cursor) {
            (Highlight::Cell, Some(cur)) => cur.row == CursorRow::Data(row) && cur.col == col,
            (Highlight::Row, Some(cur)) => cur.row == CursorRow::Data(row),
            _ => false,
        }
    }

    /// The edit buffer, when it replaces the cell at `row`.
    fn editing(&self, row: CursorRow, col: usize) -> Option<&str> {
        let cur = self.cursor?;
        if cur.row == row && cur.col == col {
            self.source.edit_buffer()
        } else {
            None
        }
    }

    /// The style of the gap after a cell: the cell's own in a row-highlighting
    /// grid (one band across the row), the base style otherwise.
    fn gap_style(&self, cell: Style) -> Style {
        if self.look.highlight == Highlight::Row {
            cell
        } else {
            self.look.base
        }
    }

    /// Draw the header line.
    fn header(&self, buf: &mut Buffer, headers: &[String]) {
        let mut x = self.area.x;
        for &c in self.cols {
            let style = if self.header_selected(c) {
                self.look.selected
            } else {
                self.look.header
            };
            let text = self
                .editing(CursorRow::Header, c)
                .or_else(|| headers.get(c).map(String::as_str))
                .unwrap_or("");
            if !self.put(buf, &mut x, self.area.y, text, c, style) {
                break;
            }
        }
    }

    /// Draw data row `row` at line `y` from its already-read cells.
    fn row(&self, buf: &mut Buffer, row: usize, cells: &[Cow<'_, str>], y: u16) {
        let mut x = self.area.x;
        for &c in self.cols {
            let selected = self.cell_selected(row, c);
            let style = self
                .source
                .cell_style(row, c, selected)
                .unwrap_or(if selected {
                    self.look.selected
                } else {
                    self.look.base
                });
            let text = self
                .editing(CursorRow::Data(row), c)
                .or_else(|| cells.get(c).map(AsRef::as_ref))
                .unwrap_or("");
            if !self.put(buf, &mut x, y, text, c, style) {
                break;
            }
        }
    }

    /// Draw `text` fitted to column `col`'s width at `x`, then its gap, and
    /// advance `x`. False when the line is full.
    fn put(
        &self,
        buf: &mut Buffer,
        x: &mut u16,
        y: u16,
        text: &str,
        col: usize,
        style: Style,
    ) -> bool {
        let right = self.area.right();
        let Some(room) = right.checked_sub(*x).map(usize::from) else {
            return false;
        };
        if room == 0 {
            return false;
        }
        let width = self.widths.get(col).copied().unwrap_or(1);
        let fitted = fit(text, width);
        buf.set_stringn(*x, y, &fitted, width.min(room), style);
        let step = u16::try_from(width).unwrap_or(u16::MAX);
        *x = x.checked_add(step).unwrap_or(right).min(right);
        if *x < right {
            buf.set_stringn(*x, y, " ", 1, self.gap_style(style));
            *x = x.checked_add(1).unwrap_or(right);
        }
        true
    }
}

#[cfg(test)]
mod tests;
