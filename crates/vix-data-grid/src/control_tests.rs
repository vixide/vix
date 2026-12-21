//! The grid actions' ids and labels, which actions each surface refuses
//! and why, and the default `GridControl` methods (a mutation pass found
//! none of them checked in this crate).

use std::borrow::Cow;

use super::*;
use crate::{GridSource, View};

/// Rows of two columns on a chosen surface, selectable or not.
struct Grid {
    surface: Surface,
    selectable: bool,
    rows: usize,
    view: View,
}

impl Grid {
    fn new(surface: Surface, selectable: bool, rows: usize) -> Self {
        Grid {
            surface,
            selectable,
            rows,
            view: View::new(),
        }
    }

    fn select(mut self, ids: &[RowId]) -> Self {
        for &id in ids {
            self.view.selection_mut().insert(id);
        }
        self
    }
}

impl GridSource for Grid {
    fn row_count(&self) -> usize {
        self.rows
    }
    fn col_count(&self) -> usize {
        2
    }
    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Owned(format!("h{col}"))
    }
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        Cow::Owned(format!("{row}.{col}"))
    }
    fn editable(&self) -> bool {
        false
    }
    fn revision(&self) -> u64 {
        0
    }
}

impl GridControl for Grid {
    fn surface(&self) -> Surface {
        self.surface
    }
    fn view(&self) -> &View {
        &self.view
    }
    fn view_mut(&mut self) -> &mut View {
        &mut self.view
    }
    fn shown_ids(&self) -> Vec<RowId> {
        (0..self.rows)
            .filter_map(|r| RowId::try_from(r).ok())
            .collect()
    }
    fn cursor_row(&self) -> Option<usize> {
        (self.rows > 0).then_some(0)
    }
    fn set_cursor_row(&mut self, _row: usize) {}
    fn selectable(&self) -> bool {
        self.selectable
    }
    fn sort_by(&mut self, _col: usize, _add: bool) -> Option<String> {
        None
    }
    fn headers(&self) -> Vec<String> {
        vec!["h0".into(), "h1".into()]
    }
    fn action_rows(&self) -> Vec<Vec<String>> {
        (0..self.rows)
            .map(|r| vec![format!("{r}.0"), format!("{r}.1")])
            .collect()
    }
}

#[test]
fn every_action_round_trips_through_its_id_and_has_a_label() {
    let mut ids = std::collections::BTreeSet::new();
    for &action in ACTIONS {
        assert!(
            action.id().starts_with("grid."),
            "{action:?}: {}",
            action.id()
        );
        assert!(action.label().starts_with("menu.item.grid."), "{action:?}");
        assert_eq!(
            action.label(),
            format!("menu.item.{}", action.id()),
            "{action:?}"
        );
        assert_eq!(GridAction::from_id(action.id()), Some(action));
        assert!(ids.insert(action.id()), "{} twice", action.id());
    }
    assert_eq!(GridAction::from_id("grid.nothing"), None);
    assert_eq!(GridAction::from_id(""), None);
}

#[test]
fn each_surface_refuses_what_it_cannot_do_and_why() {
    use GridAction::{
        ClearSelection, CopyCsv, CopySqlInsert, DeleteRows, DuplicateRows, SelectAll,
    };
    let table = Grid::new(Surface::TableEditor, true, 3).select(&[1]);
    let column = Grid::new(Surface::ColumnView, true, 3).select(&[1]);
    let results = Grid::new(Surface::Results, true, 3).select(&[1]);
    assert_eq!(
        refusal(&table, CopySqlInsert),
        Some("ui.grid_reason_results_only")
    );
    assert_eq!(
        refusal(&column, CopySqlInsert),
        Some("ui.grid_reason_results_only")
    );
    assert_eq!(refusal(&results, CopySqlInsert), None);
    assert_eq!(
        refusal(&column, DeleteRows),
        Some("ui.grid_reason_outline_rows")
    );
    assert_eq!(refusal(&table, DeleteRows), None);
    assert_eq!(refusal(&results, DeleteRows), None);
    assert_eq!(refusal(&table, DuplicateRows), None);
    assert_eq!(
        refusal(&column, DuplicateRows),
        Some("ui.grid_reason_table_editor_only")
    );
    assert_eq!(
        refusal(&results, DuplicateRows),
        Some("ui.grid_reason_table_editor_only")
    );
    for grid in [&table, &column, &results] {
        assert_eq!(refusal(grid, CopyCsv), None, "{:?}", grid.surface);
        assert_eq!(refusal(grid, SelectAll), None);
        assert_eq!(refusal(grid, ClearSelection), None, "something is selected");
    }
}

#[test]
fn selection_actions_need_checkboxes_and_a_selection() {
    let plain = Grid::new(Surface::TableEditor, false, 3);
    assert_eq!(
        refusal(&plain, GridAction::SelectAll),
        Some("ui.grid_reason_no_checkboxes")
    );
    assert_eq!(
        refusal(&plain, GridAction::ClearSelection),
        Some("ui.grid_reason_no_checkboxes")
    );
    let none_selected = Grid::new(Surface::TableEditor, true, 3);
    assert_eq!(
        refusal(&none_selected, GridAction::ClearSelection),
        Some("ui.grid_reason_nothing_selected")
    );
    assert_eq!(
        refusal(&none_selected, GridAction::SelectAll),
        None,
        "nothing selected is fine for Select All"
    );
}

#[test]
fn an_action_on_no_rows_is_refused() {
    let empty = Grid::new(Surface::TableEditor, true, 0);
    assert_eq!(
        refusal(&empty, GridAction::CopyCsv),
        Some("ui.grid_reason_no_rows")
    );
    assert_eq!(
        refusal(&empty, GridAction::DeleteRows),
        Some("ui.grid_reason_no_rows")
    );
    assert_eq!(
        refusal(&empty, GridAction::SelectAll),
        None,
        "selection actions are not about rows"
    );
}

#[test]
fn the_default_methods_do_nothing_and_say_so() {
    let mut grid = Grid::new(Surface::TableEditor, true, 2);
    assert_eq!(grid.delete_rows(), None);
    assert_eq!(grid.duplicate_rows(), None);
    assert_eq!(grid.sql_insert(&[vec!["a".into()]]), None);
    assert_eq!(grid.refuse(GridAction::CopyCsv), None);
}

#[test]
fn hand_widths_survive_a_round_trip_and_unset_ones_stay_unset() {
    let mut grid = Grid::new(Surface::TableEditor, true, 2);
    assert!(
        grid.kept_widths().iter().all(|&w| w == 0),
        "{:?}",
        grid.kept_widths()
    );
    grid.keep_widths(&[0, 17, -3]);
    assert_eq!(grid.kept_widths(), vec![0, 17, 0]);
    assert_eq!(grid.view().hand_widths(), vec![None, Some(17), None]);
    let mut again = Grid::new(Surface::TableEditor, true, 2);
    again.keep_widths(&grid.kept_widths());
    assert_eq!(again.kept_widths(), grid.kept_widths());
}
