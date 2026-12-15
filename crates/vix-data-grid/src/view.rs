//! [`View`]: the remembered scroll offsets, the width cache, the visible
//! rows and columns, and drawing.

use std::borrow::Cow;
use std::ops::Range;

use crate::{
    Buffer, ColumnWidth, Cursor, CursorRow, GridSource, Highlight, Look, Rect, SAMPLE_ROWS,
    SORT_ASCENDING, SORT_DESCENDING, SortMark, Style, add_or, display_width, fit, sub_or,
};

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
}

impl View {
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
        let sort = source.sort();
        let headers: Vec<String> = (0..cols)
            .map(|c| header_text(&source.header(c), c, sort))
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

/// The header text of column `col`, with the sort marker in front.
fn header_text(name: &str, col: usize, sort: Option<SortMark>) -> String {
    match sort {
        Some(SortMark {
            col: c,
            ascending: true,
        }) if c == col => format!("{SORT_ASCENDING}{name}"),
        Some(SortMark {
            col: c,
            ascending: false,
        }) if c == col => format!("{SORT_DESCENDING}{name}"),
        _ => name.to_string(),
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
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeSet;

    /// A grid over owned rows that records which rows were read.
    struct Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        revision: u64,
        cursor: Option<Cursor>,
        edit: Option<String>,
        sort: Option<SortMark>,
        reads: RefCell<BTreeSet<usize>>,
        cell_calls: RefCell<usize>,
    }

    impl Table {
        fn new(headers: &[&str], rows: Vec<Vec<String>>) -> Self {
            Table {
                headers: headers.iter().map(ToString::to_string).collect(),
                rows,
                revision: 0,
                cursor: Some(Cursor {
                    row: CursorRow::Data(0),
                    col: 0,
                }),
                edit: None,
                sort: None,
                reads: RefCell::default(),
                cell_calls: RefCell::default(),
            }
        }

        fn numbered(n: usize, cols: usize) -> Self {
            let headers: Vec<String> = (0..cols).map(|c| format!("h{c}")).collect();
            let refs: Vec<&str> = headers.iter().map(String::as_str).collect();
            Table::new(
                &refs,
                (0..n)
                    .map(|r| (0..cols).map(|c| format!("r{r}c{c}")).collect())
                    .collect(),
            )
        }

        /// The rows read since the last call.
        fn take_reads(&self) -> BTreeSet<usize> {
            std::mem::take(&mut self.reads.borrow_mut())
        }

        fn at(&mut self, row: usize) {
            self.cursor = Some(Cursor {
                row: CursorRow::Data(row),
                col: self.cursor.map_or(0, |c| c.col),
            });
        }
    }

    impl GridSource for Table {
        fn row_count(&self) -> usize {
            self.rows.len()
        }
        fn col_count(&self) -> usize {
            self.headers.len()
        }
        fn header(&self, col: usize) -> Cow<'_, str> {
            Cow::Borrowed(self.headers.get(col).map_or("", String::as_str))
        }
        fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
            self.reads.borrow_mut().insert(row);
            *self.cell_calls.borrow_mut() += 1;
            Cow::Borrowed(
                self.rows
                    .get(row)
                    .and_then(|r| r.get(col))
                    .map_or("", String::as_str),
            )
        }
        fn editable(&self) -> bool {
            true
        }
        fn revision(&self) -> u64 {
            self.revision
        }
        fn cursor(&self) -> Option<Cursor> {
            self.cursor
        }
        fn edit_buffer(&self) -> Option<&str> {
            self.edit.as_deref()
        }
        fn sort(&self) -> Option<SortMark> {
            self.sort
        }
    }

    fn look() -> Look {
        Look::default()
    }

    /// Draw into a `w` x `h` buffer and return its lines, with the blank
    /// cell after a wide character dropped so each line reads as shown.
    fn draw(view: &mut View, source: &Table, w: u16, h: u16) -> Vec<String> {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        view.render(source, &look(), area, &mut buf);
        (0..h)
            .map(|y| {
                let mut line = String::new();
                let mut x = 0;
                while x < w {
                    let symbol = buf[(x, y)].symbol();
                    line.push_str(symbol);
                    x += u16::try_from(display_width(symbol).max(1)).unwrap();
                }
                line
            })
            .collect()
    }

    /// The display column where `needle` starts on `line`.
    fn column_of(line: &str, needle: &str) -> Option<usize> {
        line.find(needle).map(|i| display_width(&line[..i]))
    }

    #[test]
    fn a_cjk_column_keeps_the_next_column_aligned() {
        let source = Table::new(
            &["name", "id"],
            vec![
                vec!["日本語".into(), "1".into()],
                vec!["ab".into(), "2".into()],
                vec!["😀".into(), "3".into()],
            ],
        );
        let lines = draw(&mut View::new(), &source, 40, 5);
        let at: Vec<_> = ["id", "1", "2", "3"]
            .iter()
            .zip(&lines)
            .map(|(n, l)| column_of(l, n))
            .collect();
        assert!(
            at.iter().all(|c| *c == at[0] && c.is_some()),
            "{lines:?} {at:?}"
        );
        assert_eq!(
            at[0],
            Some(7),
            "the CJK column is six columns wide plus its gap"
        );
    }

    #[test]
    fn a_cut_cell_ends_in_an_ellipsis_and_keeps_alignment() {
        let wide = "漢".repeat(20);
        let source = Table::new(&["a", "b"], vec![vec![wide, "x".into()]]);
        let lines = draw(&mut View::new(), &source, 60, 3);
        assert!(lines[1].contains('\u{2026}'), "{lines:?}");
        // 24 columns (the band's maximum) and a gap.
        assert_eq!(column_of(&lines[1], "x"), Some(25), "{lines:?}");
    }

    #[test]
    fn idle_frames_read_only_the_visible_rows() {
        let mut source = Table::numbered(10_000, 5);
        let mut view = View::new();
        draw(&mut view, &source, 80, 11);
        let first = source.take_reads();
        assert_eq!(
            first.len(),
            SAMPLE_ROWS,
            "the sample covers the 10 visible rows"
        );
        for _ in 0..3 {
            draw(&mut view, &source, 80, 11);
            assert_eq!(source.take_reads(), (0..10).collect(), "an idle frame");
        }
        // Scroll to the middle and the end: only the window is read.
        source.at(5_000);
        draw(&mut view, &source, 80, 11);
        assert_eq!(source.take_reads(), (4_991..5_001).collect());
        assert_eq!(view.visible_rows(), 4_991..5_001);
        source.at(9_999);
        draw(&mut view, &source, 80, 11);
        assert_eq!(source.take_reads(), (9_990..10_000).collect());
        assert_eq!(view.row_scroll(), 9_990);
        // Paging back up a window reads that window.
        source.at(9_980);
        draw(&mut view, &source, 80, 11);
        assert_eq!(source.take_reads(), (9_980..9_990).collect());
    }

    #[test]
    fn a_new_revision_samples_again() {
        let mut source = Table::numbered(1_000, 2);
        let mut view = View::new();
        draw(&mut view, &source, 40, 6);
        source.take_reads();
        source.revision += 1;
        draw(&mut view, &source, 40, 6);
        assert_eq!(source.take_reads().len(), SAMPLE_ROWS);
    }

    #[test]
    fn widths_widen_as_wider_cells_scroll_in_and_never_shrink_while_scrolling() {
        let mut rows: Vec<Vec<String>> =
            (0..200).map(|r| vec![format!("{r}"), "x".into()]).collect();
        rows[150][0] = "a much wider cell".into();
        let mut source = Table::new(&["n", "x"], rows);
        let mut view = View::new();
        draw(&mut view, &source, 60, 6);
        assert_eq!(view.widths()[0], 3, "header and sample: the minimum");
        source.at(150);
        draw(&mut view, &source, 60, 6);
        assert_eq!(view.widths()[0], 17, "widened by the visible row");
        source.at(0);
        draw(&mut view, &source, 60, 6);
        assert_eq!(view.widths()[0], 17, "scrolling back does not narrow it");
        // An edit is a new revision: the widths are measured afresh.
        source.revision += 1;
        draw(&mut view, &source, 60, 6);
        assert_eq!(view.widths()[0], 3);
    }

    #[test]
    fn the_horizontal_scroll_is_remembered_and_follows_the_cursor() {
        let mut source = Table::numbered(3, 12);
        let mut view = View::new();
        source.cursor = Some(Cursor {
            row: CursorRow::Data(0),
            col: 11,
        });
        draw(&mut view, &source, 30, 4);
        let scrolled = view.col_scroll();
        assert!(scrolled > 0);
        assert!(view.visible_cols().contains(&11));
        // Moving left inside the visible columns keeps the offset.
        source.cursor = Some(Cursor {
            row: CursorRow::Data(0),
            col: scrolled + 1,
        });
        draw(&mut view, &source, 30, 4);
        assert_eq!(view.col_scroll(), scrolled, "remembered");
        // Moving left of it scrolls back.
        source.cursor = Some(Cursor {
            row: CursorRow::Data(0),
            col: 0,
        });
        draw(&mut view, &source, 30, 4);
        assert_eq!(view.col_scroll(), 0);
    }

    #[test]
    fn the_sort_marker_and_edit_buffer_are_drawn() {
        let mut source = Table::numbered(2, 2);
        source.sort = Some(SortMark {
            col: 1,
            ascending: false,
        });
        source.edit = Some("ty".into());
        let lines = draw(&mut View::new(), &source, 40, 3);
        assert!(lines[0].contains("\u{25bc}h1"), "{lines:?}");
        assert!(lines[1].starts_with("ty   "), "{lines:?}");
        source.sort = Some(SortMark {
            col: 0,
            ascending: true,
        });
        source.cursor = Some(Cursor {
            row: CursorRow::Header,
            col: 1,
        });
        let lines = draw(&mut View::new(), &source, 40, 3);
        assert!(lines[0].starts_with("\u{25b2}h0"), "{lines:?}");
        assert!(lines[0].contains(" ty "), "editing the header: {lines:?}");
    }

    #[test]
    fn highlight_styles_the_cell_or_the_whole_row() {
        let source = Table::numbered(3, 3);
        let selected = Style::new().add_modifier(ratatui_core::style::Modifier::REVERSED);
        let area = Rect::new(0, 0, 30, 4);
        for (highlight, gap_selected) in [(Highlight::Cell, false), (Highlight::Row, true)] {
            let mut buf = Buffer::empty(area);
            let look = Look {
                selected,
                highlight,
                ..Look::default()
            };
            View::new().render(&source, &look, area, &mut buf);
            assert_eq!(buf[(0, 1)].style().add_modifier, selected.add_modifier);
            let gap = buf[(4, 1)].style().add_modifier == selected.add_modifier;
            assert_eq!(gap, gap_selected, "{highlight:?}");
            let second = buf[(5, 1)].style().add_modifier == selected.add_modifier;
            assert_eq!(second, gap_selected, "{highlight:?}");
        }
        let mut buf = Buffer::empty(area);
        let look = Look {
            selected,
            highlight: Highlight::None,
            ..Look::default()
        };
        View::new().render(&source, &look, area, &mut buf);
        assert_ne!(buf[(0, 1)].style().add_modifier, selected.add_modifier);
    }

    #[test]
    fn column_width_rules_bound_fix_and_adjust() {
        let view = View {
            measured: vec![50, 2],
            ..View::default()
        };
        assert_eq!(view.width_of(0, ColumnWidth::auto(3, 24), 4), 24);
        assert_eq!(view.width_of(1, ColumnWidth::auto(3, 24), 1), 3);
        assert_eq!(view.width_of(1, ColumnWidth::auto(1, 24), 1), 2);
        let fixed = ColumnWidth {
            fixed: Some(10),
            delta: -9,
            ..ColumnWidth::auto(3, 40)
        };
        assert_eq!(view.width_of(0, fixed, 4), 3, "floored at the minimum");
        let wider = ColumnWidth {
            delta: 5,
            ..ColumnWidth::auto(3, 40)
        };
        assert_eq!(view.width_of(1, wider, 4), 9);
        let huge = ColumnWidth {
            delta: i32::MIN,
            ..ColumnWidth::auto(3, 40)
        };
        assert_eq!(view.width_of(0, huge, 4), 3);
    }

    #[test]
    fn empty_tiny_and_short_grids_draw_without_panicking() {
        let mut view = View::new();
        let empty = Table::new(&[], Vec::new());
        draw(&mut view, &empty, 10, 3);
        assert_eq!(view.visible_cols(), [0usize; 0]);
        let one = Table::numbered(1, 1);
        draw(&mut view, &one, 1, 1);
        draw(&mut view, &one, 0, 0);
        let mut v = View::new();
        v.follow_row(5, 0, 0);
        assert_eq!(v.row_scroll(), 0);
        v.follow_row(5, 2, 10);
        assert_eq!(v.row_scroll(), 4);
        v.follow_row(9, 20, 10);
        assert_eq!(v.row_scroll(), 0, "everything fits");
        v.set_row_scroll(3);
        v.set_col_scroll(2);
        v.invalidate();
        assert_eq!((v.row_scroll(), v.col_scroll()), (3, 2));
    }
}
