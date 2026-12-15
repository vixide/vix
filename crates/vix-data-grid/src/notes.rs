//! The status-line text the grids share (T1030, T1031), translated here so
//! the three grids say the same thing the same way.

use crate::keys::GridCommand;
use crate::selection::SelectionCount;

/// "N of M selected", with the rows the filter hides counted apart; empty
/// when nothing is selected.
#[must_use]
pub fn selected(count: SelectionCount) -> String {
    if count.selected == 0 && count.hidden == 0 {
        String::new()
    } else if count.hidden == 0 {
        t!(
            "status.grid_selected",
            selected = count.selected,
            total = count.visible
        )
        .to_string()
    } else {
        t!(
            "status.grid_selected_hidden",
            selected = count.selected,
            total = count.visible,
            hidden = count.hidden
        )
        .to_string()
    }
}

/// Why a grid cannot do `command`, for its status line.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The grid has no checkbox column (Column View until its setting is on).
    NoSelection,
    /// Nothing to search for: no filter text has been typed.
    NoQuery,
    /// The grid has no cell to copy.
    NothingToCopy,
}

/// The status-line text for a refused key.
#[must_use]
pub fn refused(refusal: Refusal) -> String {
    match refusal {
        Refusal::NoSelection => t!("status.grid_no_selection").to_string(),
        Refusal::NoQuery => t!("status.grid_no_query").to_string(),
        Refusal::NothingToCopy => t!("status.grid_nothing_to_copy").to_string(),
    }
}

/// "Not found: …" for a find that matched no cell.
#[must_use]
pub fn not_found(query: &str) -> String {
    t!("status.grid_not_found", query = query).to_string()
}

/// What a copy put on the clipboard: the cell, or `rows` rows.
#[must_use]
pub fn copied(command: GridCommand, rows: usize) -> String {
    if command == GridCommand::CopyCell {
        t!("status.grid_copied_cell").to_string()
    } else {
        t!("status.grid_copied_rows", count = rows).to_string()
    }
}

/// What deleting rows from the context menu did (T1033).
#[must_use]
pub fn rows_deleted(count: usize) -> String {
    t!("status.grid_rows_deleted", count = count).to_string()
}

/// What duplicating rows from the context menu did (T1033).
#[must_use]
pub fn rows_duplicated(count: usize) -> String {
    t!("status.grid_rows_duplicated", count = count).to_string()
}

/// Why a grid with one sort key refuses a second (the results grid, T1034).
#[must_use]
pub fn one_sort_key() -> String {
    t!("status.grid_one_sort_key").to_string()
}
