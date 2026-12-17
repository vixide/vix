//! Several sort keys in the results grid, as in the Table Editor (T1034):
//! a plain header click or `s` cycles one key, `Shift+click` or `S` adds
//! a further key, turns it descending, then removes it.
//!
//! `Grid::sort` is a public single key in a published crate, so it stays
//! the first key and the further keys live in `Browser` beside it. Code
//! that sets `Grid::sort` itself (or calls `Grid::cycle_sort`) is still
//! honored: when the field no longer names the first kept key, the grid
//! sorts by the field alone.

use vix_data_grid::SortMark;

use crate::Browser;

impl Browser {
    /// The keys the results grid sorts by, the first deciding first; empty
    /// when it keeps arrival order. The first is always `Grid::sort`.
    #[must_use]
    pub fn results_sort_keys(&self) -> Vec<SortMark> {
        let Some((col, ascending)) = self.grid.sort else {
            return Vec::new();
        };
        let first = SortMark { col, ascending };
        if self.sort_keys.first() == Some(&first) {
            self.sort_keys.clone()
        } else {
            vec![first]
        }
    }

    /// The rows shown, as indices into `Grid::rows`: filtered, and sorted
    /// by every key ([`Browser::results_sort_keys`]). Use this rather than
    /// `Grid::filtered`, which knows only the first key.
    #[must_use]
    pub fn shown_rows(&self) -> Vec<usize> {
        self.grid.filtered_by(&self.results_sort_keys())
    }

    /// The `Grid::rows` index of the cursor's row in [`Browser::shown_rows`].
    #[must_use]
    pub fn shown_selected_index(&self) -> Option<usize> {
        self.shown_rows().get(self.grid.sel).copied()
    }

    /// The cursor's row in [`Browser::shown_rows`].
    #[must_use]
    pub fn shown_selected_row(&self) -> Option<&[String]> {
        let row = self.shown_selected_index()?;
        self.grid.rows.get(row).map(Vec::as_slice)
    }

    /// The cursor's cell in [`Browser::shown_rows`].
    #[must_use]
    pub fn shown_selected_cell(&self) -> Option<&str> {
        let row = self.shown_selected_row()?;
        Some(super::cell(row, self.grid.cur_col))
    }

    /// Sort by column `col` and move the cursor there: plainly (a header
    /// click, `s`) cycle it as the only key; with `add` (`Shift+click`,
    /// `S`) add it as a further key, or turn it descending, or remove it.
    pub fn sort_results(&mut self, col: usize, add: bool) {
        let last = self.grid.headers.len().checked_sub(1).unwrap_or(col);
        let col = col.min(last);
        self.grid.cur_col = col;
        let keys = self.results_sort_keys();
        let next = if add {
            vix_data_grid::add_sort_key(&keys, col)
        } else {
            vix_data_grid::cycle_sort_keys(&keys, col)
        };
        self.grid.sort = next.first().map(|k| (k.col, k.ascending));
        self.sort_keys = next;
    }
}

#[cfg(test)]
mod tests {
    use vix_data_grid::SortMark;

    use crate::Browser;
    use crate::test_support::workbench;

    fn mark(col: usize, ascending: bool) -> SortMark {
        SortMark { col, ascending }
    }

    /// Department, salary, name; two NULL (empty) salaries.
    fn people() -> Browser {
        let mut b = workbench(false, &[]);
        let row = |d: &str, s: &str, n: &str| vec![d.to_string(), s.to_string(), n.to_string()];
        b.set_results(
            vec!["dept".into(), "salary".into(), "name".into()],
            vec![
                row("ops", "10", "ann"),  // 0
                row("dev", "9", "bob"),   // 1
                row("ops", "", "cyd"),    // 2
                row("dev", "100", "dee"), // 3
                row("ops", "2", "eve"),   // 4
                row("dev", "", "fay"),    // 5
            ],
        );
        b
    }

    #[test]
    fn two_keys_sort_in_order_with_nulls_last_both_ways() {
        let mut b = people();
        b.sort_results(0, false);
        b.sort_results(1, true);
        assert_eq!(b.results_sort_keys(), vec![mark(0, true), mark(1, true)]);
        assert_eq!(
            b.grid.sort,
            Some((0, true)),
            "the old field is the first key"
        );
        // dev: 9, 100 (numbers, not text), NULL; ops: 2, 10, NULL.
        assert_eq!(b.shown_rows(), vec![1, 3, 5, 4, 0, 2]);
        // Shift on the second key again reverses it; NULLs stay last.
        b.sort_results(1, true);
        assert_eq!(b.results_sort_keys(), vec![mark(0, true), mark(1, false)]);
        assert_eq!(b.shown_rows(), vec![3, 1, 5, 0, 4, 2]);
        // The cursor follows: the shown row 1 is bob.
        b.grid.sel = 1;
        assert_eq!(b.shown_selected_index(), Some(1));
        assert_eq!(
            b.shown_selected_cell(),
            Some("9"),
            "the cursor moved to salary"
        );
        assert_eq!(b.shown_selected_row().map(|r| r[2].as_str()), Some("bob"));
        // A third time removes it; the first key stays.
        b.sort_results(1, true);
        assert_eq!(b.results_sort_keys(), vec![mark(0, true)]);
        assert_eq!(
            b.shown_rows(),
            vec![1, 3, 5, 0, 2, 4],
            "stable within a dept"
        );
    }

    #[test]
    fn removing_the_first_key_promotes_the_next_and_a_plain_sort_is_one_key() {
        let mut b = people();
        b.sort_results(0, true);
        b.sort_results(2, true);
        b.sort_results(0, true); // descending
        b.sort_results(0, true); // removed
        assert_eq!(b.results_sort_keys(), vec![mark(2, true)]);
        assert_eq!(b.grid.sort, Some((2, true)));
        b.sort_results(1, true);
        b.sort_results(0, false);
        assert_eq!(
            b.results_sort_keys(),
            vec![mark(0, true)],
            "s goes back to one key"
        );
        b.sort_results(0, false);
        b.sort_results(0, false);
        assert_eq!(b.results_sort_keys(), Vec::<SortMark>::new());
        assert_eq!(b.grid.sort, None);
        assert_eq!(b.shown_rows(), (0..6).collect::<Vec<_>>());
    }

    #[test]
    fn setting_the_public_field_still_sorts_and_a_new_result_clears_the_keys() {
        let mut b = people();
        b.sort_results(0, false);
        b.sort_results(1, true);
        b.grid.sort = Some((2, false));
        assert_eq!(
            b.results_sort_keys(),
            vec![mark(2, false)],
            "the field wins"
        );
        assert_eq!(b.shown_rows(), b.grid.filtered());
        b.sort_results(0, false);
        b.sort_results(1, true);
        b.set_results(vec!["k".into()], vec![vec!["v".into()]]);
        assert_eq!(b.results_sort_keys(), Vec::<SortMark>::new());
    }
}
