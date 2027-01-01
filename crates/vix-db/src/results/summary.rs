//! The selection summary of the results grid (T1180): the selected rows'
//! cells in the cursor's column, as the grid shows them.

use std::hash::{DefaultHasher, Hash, Hasher};

use vix_data_grid::Summary;

use crate::Browser;

impl Browser {
    /// The summary of the selected rows' cells in the cursor's column, staged
    /// values in place of loaded ones, rows the filter hides included;
    /// `None` with no row selected. It reads the cells again only after a
    /// change, so the host may ask on every frame.
    pub fn selection_summary(&mut self) -> Option<Summary> {
        let revision = self.cells_revision();
        let Browser {
            grid_view,
            grid,
            edits,
            ..
        } = self;
        let col = grid.cur_col;
        grid_view
            .selection_summary(revision, col, |selection, tally| {
                for row in selection.ids().filter_map(|id| usize::try_from(id).ok()) {
                    let Some(cells) = grid.rows.get(row) else {
                        continue;
                    };
                    let cell = match edits.get(&(row, col)) {
                        Some((_, staged)) => staged,
                        None => cells.get(col).map_or("", String::as_str),
                    };
                    tally.add(cell);
                }
            })
            .cloned()
    }

    /// A number that changes when a cell shown may have: a new result set or
    /// more rows (a new result also clears the selection) and any staged
    /// value. The grid's fields are public, so it cannot count its changes.
    fn cells_revision(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.grid.rows.as_ptr().addr().hash(&mut hasher);
        self.grid.rows.len().hash(&mut hasher);
        for (at, (_, staged)) in &self.edits {
            (at, staged).hash(&mut hasher);
        }
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser() -> Browser {
        let mut b = Browser::new(Vec::new());
        let row = |n: &str, s: &str| vec![n.to_string(), s.to_string()];
        b.grid.set(
            vec!["n".into(), "s".into()],
            vec![row("1", "ada"), row("2", "bob"), row("", "cyd")],
        );
        b
    }

    fn sum(b: &mut Browser) -> Option<String> {
        b.selection_summary().and_then(|s| s.sum)
    }

    #[test]
    fn the_cursor_column_of_the_selected_rows_is_summarized() {
        let mut b = browser();
        assert_eq!(b.selection_summary(), None, "nothing selected");
        b.grid_view_mut().selection_mut().replace([0, 1, 2]);
        let s = b.selection_summary().unwrap();
        assert_eq!((s.count, s.empty, s.sum.as_deref()), (2, 1, Some("3")));
        // A filter hides rows; they stay selected and summed.
        b.grid.filter = "bob".into();
        assert_eq!(sum(&mut b).as_deref(), Some("3"));
        b.grid.cur_col = 1;
        let s = b.selection_summary().unwrap();
        assert_eq!((s.count, s.numbers, s.sum), (3, 0, None));
    }

    #[test]
    fn a_staged_value_typed_over_is_summed_anew_and_a_new_result_drops_it() {
        let mut b = browser();
        b.grid_view_mut().selection_mut().replace([0, 1]);
        for (staged, total) in [("10", "12"), ("20", "22")] {
            b.edits.insert((0, 0), ("1".into(), staged.into()));
            assert_eq!(sum(&mut b).as_deref(), Some(total));
        }
        b.edits.clear();
        assert_eq!(sum(&mut b).as_deref(), Some("3"));
        b.set_results(vec!["n".into()], vec![vec!["5".into()]]);
        assert_eq!(b.selection_summary(), None);
    }
}
