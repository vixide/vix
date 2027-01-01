//! The query-results grid: a scrollable table with filtering and sorting.
//!
//! Holds the headers and rows of the last statement's output plus view state
//! (selected row and column, vertical scroll, first visible column for wide
//! result sets, a live substring filter typed after `/`, and a numeric-aware
//! sort cycled per column). Pure state — the UI sizes columns and draws; row
//! counts come from [`Grid::filtered`].
//!
//! # Indexing model
//!
//! `rows` always holds the data in arrival order. Everything the user sees
//! goes through [`Grid::filtered`], which yields *indices into `rows`* after
//! applying the filter and sort; [`Grid::sel`] and [`Grid::scroll`] are
//! positions in **that** list, not in `rows`. Code that needs a stable row
//! identity (staged cell edits) must use [`Grid::selected_index`], which maps
//! back to the underlying row. Every cell is a `String`: SQL `NULL` and the
//! empty string are indistinguishable at this layer. Owning spec:
//! `crates/vix-db/spec/index.md` ("Results Display").

use std::borrow::Cow;

use vix_data_grid::SortMark;

mod control;
mod keys;
mod sort;
mod summary;

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// The results table plus its view state.
///
/// The `Default` grid is empty; [`Grid::set`] loads a result and resets the
/// view state, [`Grid::append_rows`] extends it for streamed batches.
#[derive(Debug, Clone, Default)]
pub struct Grid {
    /// Column headers.
    pub headers: Vec<String>,
    /// Data rows (each padded to the header count).
    pub rows: Vec<Vec<String>>,
    /// Selected index into [`Grid::filtered`].
    pub sel: usize,
    /// First visible filtered-row index.
    pub scroll: usize,
    /// First visible column (horizontal scroll).
    pub col_off: usize,
    /// The selected column (sort target, cell-viewer/yank source).
    pub cur_col: usize,
    /// Active sort: `(column, ascending)`. `None` keeps arrival order. With
    /// several keys this is the first ([`crate::Browser::results_sort_keys`]).
    pub sort: Option<(usize, bool)>,
    /// Case-insensitive substring the rows are filtered by.
    pub filter: String,
    /// Whether the filter box is capturing typed keys.
    pub filtering: bool,
}

/// How the renderer should emphasize one results row: a `PostgreSQL` plan
/// tree (T776) marks its slowest nodes and its row misestimates (see
/// `Browser::plan_marks`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mark {
    /// One of the slowest plan nodes.
    pub hot: bool,
    /// A plan node whose row estimate is far off.
    pub warn: bool,
}

impl Grid {
    /// Replace the table contents, resetting the view state (selection,
    /// scroll, sort and filter all go back to their defaults).
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::results::Grid;
    /// let mut g = Grid::default();
    /// g.set(vec!["n".into()], vec![vec!["10".into()], vec!["9".into()]]);
    /// g.cycle_sort(); // ascending on the current column
    /// assert_eq!(g.filtered(), vec![1, 0]); // numeric, not lexicographic
    /// ```
    pub fn set(&mut self, headers: Vec<String>, rows: Vec<Vec<String>>) {
        self.headers = headers;
        self.rows = rows;
        self.sel = 0;
        self.scroll = 0;
        self.col_off = 0;
        self.cur_col = 0;
        self.sort = None;
        self.filter.clear();
        self.filtering = false;
    }

    /// Append a streamed batch of rows, keeping the current selection, sort, and
    /// filter (M4 progressive loading after [`Grid::set`] laid down the header).
    pub fn append_rows(&mut self, mut rows: Vec<Vec<String>>) {
        self.rows.append(&mut rows);
    }

    /// Indices of the rows passing the filter, in sort order (arrival order
    /// when no sort is active; all rows when the filter is empty).
    ///
    /// The filter matches a case-insensitive substring in *any* cell. The sort
    /// is stable, so equal keys keep arrival order. Recomputed on every call
    /// (O(rows)); callers that need it more than once per frame should hold on
    /// to the result.
    #[must_use]
    pub fn filtered(&self) -> Vec<usize> {
        let sort = self
            .sort
            .map(|(col, ascending)| SortMark { col, ascending });
        self.filtered_by(sort.as_slice())
    }

    /// [`Grid::filtered`] sorted by several keys, the first deciding first
    /// and each later one only among rows equal on those before it. Each key
    /// compares as the single sort does: numbers as numbers, then text, empty
    /// cells (SQL `NULL`) last in either direction. Stable; with no keys the
    /// rows keep arrival order. [`crate::Browser::shown_rows`] passes the
    /// workbench's keys.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_data_grid::SortMark;
    /// use vix_db::results::Grid;
    /// let mut g = Grid::default();
    /// let row = |a: &str, b: &str| vec![a.to_string(), b.to_string()];
    /// g.set(vec!["k".into(), "n".into()], vec![row("x", "1"), row("y", "2"), row("x", "3")]);
    /// let keys = [
    ///     SortMark { col: 0, ascending: true },
    ///     SortMark { col: 1, ascending: false },
    /// ];
    /// assert_eq!(g.filtered_by(&keys), vec![2, 0, 1]);
    /// ```
    #[must_use]
    pub fn filtered_by(&self, keys: &[SortMark]) -> Vec<usize> {
        // The comparison and filter every grid shares (`vix-data-grid`, T1030).
        let cols = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        vix_data_grid::visible_rows_by(self.rows.len(), cols, &self.filter, keys, |r, c| {
            Cow::Borrowed(self.rows.get(r).map_or("", |row| cell(row, c)))
        })
    }

    /// The selected cell's content, if the grid has one.
    #[must_use]
    pub fn selected_cell(&self) -> Option<&str> {
        let ri = *self.filtered().get(self.sel)?;
        Some(cell(self.rows.get(ri)?, self.cur_col))
    }

    /// The selected row, if the grid has one.
    #[must_use]
    pub fn selected_row(&self) -> Option<&[String]> {
        let ri = *self.filtered().get(self.sel)?;
        self.rows.get(ri).map(Vec::as_slice)
    }

    /// The underlying `rows` index of the selected row (stable across filtering
    /// and sorting), for keying staged cell edits.
    #[must_use]
    pub fn selected_index(&self) -> Option<usize> {
        self.filtered().get(self.sel).copied()
    }

    /// Move the column selection left or right, dragging the horizontal
    /// scroll along so the selection stays in view.
    ///
    /// The `3` below assumes roughly four columns fit on screen; the renderer
    /// sizes columns by content, so this is a heuristic window, not an exact
    /// fit.
    pub fn select_col(&mut self, left: bool) {
        if left {
            self.cur_col = sub_or(self.cur_col, 1, 0);
        } else {
            self.cur_col =
                add_or(self.cur_col, 1, usize::MAX).min(sub_or(self.headers.len(), 1, 0));
        }
        // Keep cur_col inside a window of col_off..=col_off+3.
        if self.cur_col < self.col_off {
            self.col_off = self.cur_col;
        } else if self.cur_col > add_or(self.col_off, 3, usize::MAX) {
            self.col_off = sub_or(self.cur_col, 3, 0);
        }
    }

    /// Cycle the sort on the selected column: ascending → descending → off.
    /// Selecting a different column starts a fresh ascending sort (the rule
    /// every grid shares, `vix_data_grid::cycle_sort`).
    pub fn cycle_sort(&mut self) {
        let sort = self
            .sort
            .map(|(col, ascending)| SortMark { col, ascending });
        self.sort = vix_data_grid::cycle_sort(sort, self.cur_col).map(|s| (s.col, s.ascending));
    }

    /// Move the selection `n` filtered rows up or down, clamped.
    pub fn step(&mut self, up: bool, n: usize) {
        self.sel = if up {
            vix_list_state::page_up(self.sel, n)
        } else {
            vix_list_state::page_down(self.sel, n, self.filtered().len())
        };
    }

    /// Jump to the first or last filtered row.
    pub fn home_end(&mut self, home: bool) {
        self.sel = if home {
            0
        } else {
            sub_or(self.filtered().len(), 1, 0)
        };
    }

    /// Append or erase one char of the live filter, clamping the selection.
    pub fn filter_key(&mut self, c: Option<char>) {
        match c {
            Some(ch) => self.filter.push(ch),
            None => {
                self.filter.pop();
            }
        }
        self.sel = self.sel.min(sub_or(self.filtered().len(), 1, 0));
    }

    /// Keep the selection within a window of `height` visible rows.
    pub fn ensure_visible(&mut self, height: usize) {
        self.scroll =
            vix_list_state::ensure_visible(self.sel, self.scroll, height, self.filtered().len());
    }
}

impl crate::Browser {
    /// How the results grid is shown: its remembered scroll offsets and column
    /// widths (`vix-data-grid`, T1029). The grid's own `scroll` and `col_off`
    /// mirror the offsets for callers that read them.
    #[must_use]
    pub fn grid_view(&self) -> &vix_data_grid::View {
        &self.grid_view
    }

    /// The results grid's view, for the host to draw it.
    pub fn grid_view_mut(&mut self) -> &mut vix_data_grid::View {
        &mut self.grid_view
    }
}

/// The cell at `col`, empty when the row is short.
pub(crate) fn cell(row: &[String], col: usize) -> &str {
    row.get(col).map_or("", String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        let mut g = Grid::default();
        g.set(
            vec!["id".into(), "name".into()],
            vec![
                vec!["1".into(), "Ada Lovelace".into()],
                vec!["2".into(), "Grace Hopper".into()],
                vec!["3".into(), "Radia Perlman".into()],
            ],
        );
        g
    }

    #[test]
    fn filter_matches_any_cell_case_insensitively() {
        let mut g = grid();
        for c in "ada".chars() {
            g.filter_key(Some(c));
        }
        assert_eq!(g.filtered(), vec![0]);
        g.filter_key(None); // backspace -> "ad"
        assert_eq!(g.filtered(), vec![0, 2], "'ad' matches Ada and Radia");
        g.filter.clear();
        assert_eq!(g.filtered().len(), 3);
    }

    #[test]
    fn selection_clamps_to_the_filtered_set() {
        let mut g = grid();
        g.step(false, 10);
        assert_eq!(g.sel, 2, "clamped to the last row");
        for c in "hopper".chars() {
            g.filter_key(Some(c));
        }
        assert_eq!(g.sel, 0, "selection pulled back inside the filtered set");
    }

    #[test]
    fn column_selection_clamps_and_drags_the_scroll() {
        let mut g = Grid::default();
        g.set(
            (0..8).map(|i| format!("c{i}")).collect(),
            vec![(0..8).map(|i| i.to_string()).collect()],
        );
        for _ in 0..6 {
            g.select_col(false);
        }
        assert_eq!(g.cur_col, 6);
        assert_eq!(g.col_off, 3, "scroll follows a far-right selection");
        for _ in 0..10 {
            g.select_col(false);
        }
        assert_eq!(g.cur_col, 7, "clamped to the last column");
        for _ in 0..10 {
            g.select_col(true);
        }
        assert_eq!((g.cur_col, g.col_off), (0, 0));
    }

    #[test]
    fn sort_cycles_asc_desc_off_and_compares_numbers_numerically() {
        let mut g = Grid::default();
        g.set(
            vec!["n".into()],
            vec![vec!["10".into()], vec!["9".into()], vec!["100".into()]],
        );
        g.cycle_sort(); // ascending
        assert_eq!(g.filtered(), vec![1, 0, 2], "9 < 10 < 100 numerically");
        g.cycle_sort(); // descending
        assert_eq!(g.filtered(), vec![2, 0, 1]);
        g.cycle_sort(); // off
        assert_eq!(g.filtered(), vec![0, 1, 2], "arrival order restored");
        g.cycle_sort();
        assert_eq!(g.sort, Some((0, true)), "cycle restarts ascending");
    }

    #[test]
    fn selected_cell_and_row_respect_filter_and_sort() {
        let mut g = grid();
        g.cur_col = 1;
        g.cycle_sort(); // sort by name ascending: Ada, Grace, Radia
        g.sel = 1;
        assert_eq!(g.selected_cell(), Some("Grace Hopper"));
        assert_eq!(g.selected_row().unwrap()[0], "2");
    }

    #[test]
    fn set_resets_the_view() {
        let mut g = grid();
        g.sel = 2;
        g.filter = "x".into();
        g.set(vec!["a".into()], vec![]);
        assert_eq!((g.sel, g.col_off), (0, 0));
        assert_eq!(g.filter, "");
    }
}
