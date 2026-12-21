//! What a host needs from a grid to drive it with the pointer and the
//! context menu (T1032, T1033, T1034), and the context menu's actions.

use crate::{Gesture, RowId, View};

/// Which grid a [`GridControl`] is, for the reasons an action is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Surface {
    /// The Table Editor (`vix-edit-table`).
    TableEditor,
    /// Org Column View (`vix-column-view`).
    ColumnView,
    /// The database results grid (`vix-db`).
    Results,
}

/// One item of a grid's context menu (T1033); each is also an action id
/// the host's `run_action` dispatches, so keymaps and the palette reach it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GridAction {
    /// Copy the rows as tab-separated text.
    CopyTsv,
    /// Copy the header and the rows as CSV.
    CopyCsv,
    /// Copy the rows as a JSON array of objects.
    CopyJson,
    /// Copy the rows as SQL `INSERT`s (results grid).
    CopySqlInsert,
    /// Delete the rows (Table Editor; staged deletes in the results grid).
    DeleteRows,
    /// Insert a copy of each row after it (Table Editor).
    DuplicateRows,
    /// Write the header and the rows to a file the host asks for (CSV, or
    /// TSV for a `.tsv` name, T1052); [`run`] gives the CSV text.
    ExportRows,
    /// Select every shown row.
    SelectAll,
    /// Clear the selection.
    ClearSelection,
    /// Open the header and the rows as CSV in a new tab, to save anywhere
    /// (what Export Selected Rows did before T1052).
    ExportRowsToTab,
}

/// The menu, top to bottom, as `(label key, action)`; `None` is a
/// separator.
pub const MENU: &[Option<GridAction>] = &[
    Some(GridAction::CopyTsv),
    Some(GridAction::CopyCsv),
    Some(GridAction::CopyJson),
    Some(GridAction::CopySqlInsert),
    None,
    Some(GridAction::DeleteRows),
    Some(GridAction::DuplicateRows),
    Some(GridAction::ExportRows),
    Some(GridAction::ExportRowsToTab),
    None,
    Some(GridAction::SelectAll),
    Some(GridAction::ClearSelection),
];

/// Every action, in menu order.
pub const ACTIONS: &[GridAction] = &[
    GridAction::CopyTsv,
    GridAction::CopyCsv,
    GridAction::CopyJson,
    GridAction::CopySqlInsert,
    GridAction::DeleteRows,
    GridAction::DuplicateRows,
    GridAction::ExportRows,
    GridAction::ExportRowsToTab,
    GridAction::SelectAll,
    GridAction::ClearSelection,
];

impl GridAction {
    /// The action id (`grid.copy_csv`).
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            GridAction::CopyTsv => "grid.copy_tsv",
            GridAction::CopyCsv => "grid.copy_csv",
            GridAction::CopyJson => "grid.copy_json",
            GridAction::CopySqlInsert => "grid.copy_sql_insert",
            GridAction::DeleteRows => "grid.delete_rows",
            GridAction::DuplicateRows => "grid.duplicate_rows",
            GridAction::ExportRows => "grid.export_rows",
            GridAction::SelectAll => "grid.select_all",
            GridAction::ClearSelection => "grid.clear_selection",
            GridAction::ExportRowsToTab => "grid.export_rows_tab",
        }
    }

    /// The i18n key of its context-menu label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            GridAction::CopyTsv => "menu.item.grid.copy_tsv",
            GridAction::CopyCsv => "menu.item.grid.copy_csv",
            GridAction::CopyJson => "menu.item.grid.copy_json",
            GridAction::CopySqlInsert => "menu.item.grid.copy_sql_insert",
            GridAction::DeleteRows => "menu.item.grid.delete_rows",
            GridAction::DuplicateRows => "menu.item.grid.duplicate_rows",
            GridAction::ExportRows => "menu.item.grid.export_rows",
            GridAction::SelectAll => "menu.item.grid.select_all",
            GridAction::ClearSelection => "menu.item.grid.clear_selection",
            GridAction::ExportRowsToTab => "menu.item.grid.export_rows_tab",
        }
    }

    /// The action with id `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<GridAction> {
        ACTIONS.iter().copied().find(|a| a.id() == id)
    }
}

/// What a grid does when a context-menu action runs on it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ActionOutcome {
    /// Put this text on the clipboard and show the note.
    Copy(String, String),
    /// Open this CSV text in a new tab and show the note.
    Export(String, String),
    /// Show this note (the grid changed itself).
    Note(String),
}

/// The grid behind a host's pointer and context menu (T1032 to T1034),
/// implemented by the Table Editor, Column View and the results grid.
/// Rows are counted as shown (filtered and sorted), the header not a row.
pub trait GridControl {
    /// Which grid this is.
    fn surface(&self) -> Surface;
    /// The grid's view.
    fn view(&self) -> &View;
    /// The grid's view, to change it.
    fn view_mut(&mut self) -> &mut View;
    /// The ids of the shown rows, in order.
    fn shown_ids(&self) -> Vec<RowId>;
    /// The cursor's shown row, if it is on one.
    fn cursor_row(&self) -> Option<usize>;
    /// Put the cursor on shown row `row`, its column kept.
    fn set_cursor_row(&mut self, row: usize);
    /// Whether rows can be selected (the grid draws its checkbox column).
    fn selectable(&self) -> bool;
    /// Cycle the sort on column `col` (a header click), or, with `add`,
    /// add it as a further key (Shift+click); the cursor moves to the
    /// column. A note for the status line when the grid cannot.
    fn sort_by(&mut self, col: usize, add: bool) -> Option<String>;
    /// The header texts.
    fn headers(&self) -> Vec<String>;
    /// The rows the context-menu actions act on: the selected rows in the
    /// order shown (rows a filter hides after them), or the cursor's row
    /// when none is selected.
    fn action_rows(&self) -> Vec<Vec<String>>;
    /// Set column `col`'s width by hand (a dragged border).
    fn set_column_width(&mut self, col: usize, width: usize) {
        self.view_mut().set_width(col, width);
    }
    /// Fit column `col` to its widest cell (a double-clicked border, `=`).
    fn fit_column(&mut self, col: usize) {
        let width = self.view().natural_width(col);
        self.set_column_width(col, width);
    }
    /// Delete the action rows (one undo step); a note, or `None` when the
    /// grid cannot.
    fn delete_rows(&mut self) -> Option<String> {
        None
    }
    /// Duplicate the action rows (one undo step); a note, or `None`.
    fn duplicate_rows(&mut self) -> Option<String> {
        None
    }
    /// The action rows as SQL `INSERT` statements, or `None`.
    fn sql_insert(&self, _rows: &[Vec<String>]) -> Option<String> {
        None
    }
    /// The widths set by hand, to keep across a reload of the same file or
    /// query (T1034): one per column, `0` for one left to measure itself.
    fn kept_widths(&self) -> Vec<i64> {
        self.view()
            .hand_widths()
            .into_iter()
            .map(|w| w.and_then(|w| i64::try_from(w).ok()).unwrap_or(0))
            .collect()
    }
    /// Give the columns widths kept from an earlier view ([`Self::kept_widths`]).
    fn keep_widths(&mut self, widths: &[i64]) {
        let hand: Vec<Option<usize>> = widths
            .iter()
            .map(|w| usize::try_from(*w).ok().filter(|w| *w > 0))
            .collect();
        self.view_mut().set_hand_widths(&hand);
    }
    /// A reason of the grid's own why `action` cannot run now (a
    /// read-only result set cannot delete), checked before the shared ones.
    fn refuse(&self, _action: GridAction) -> Option<&'static str> {
        None
    }
}

/// The i18n key of why `action` cannot run on `grid` now, or `None`
/// when it can (an item that cannot apply is shown disabled with it).
#[must_use]
pub fn refusal(grid: &dyn GridControl, action: GridAction) -> Option<&'static str> {
    if let Some(reason) = grid.refuse(action) {
        return Some(reason);
    }
    let surface = grid.surface();
    match action {
        GridAction::CopySqlInsert if surface != Surface::Results => {
            Some("ui.grid_reason_results_only")
        }
        GridAction::DeleteRows if surface == Surface::ColumnView => {
            Some("ui.grid_reason_outline_rows")
        }
        GridAction::DuplicateRows if surface != Surface::TableEditor => {
            Some("ui.grid_reason_table_editor_only")
        }
        GridAction::SelectAll | GridAction::ClearSelection if !grid.selectable() => {
            Some("ui.grid_reason_no_checkboxes")
        }
        GridAction::ClearSelection if grid.view().selection().is_empty() => {
            Some("ui.grid_reason_nothing_selected")
        }
        GridAction::SelectAll | GridAction::ClearSelection => None,
        _ if grid.action_rows().is_empty() => Some("ui.grid_reason_no_rows"),
        _ => None,
    }
}

/// Run `action` on `grid`; `Err` holds the refusal's i18n key.
///
/// # Errors
/// The reason key from [`refusal`] when the action cannot run.
pub fn run(grid: &mut dyn GridControl, action: GridAction) -> Result<ActionOutcome, &'static str> {
    if let Some(reason) = refusal(&*grid, action) {
        return Err(reason);
    }
    let rows = grid.action_rows();
    let count = rows.len();
    let copied = || t!("status.grid_copied_rows", count = count).to_string();
    Ok(match action {
        GridAction::CopyTsv => {
            let text = crate::tsv(rows.iter().map(|r| {
                r.iter()
                    .map(|c| std::borrow::Cow::Borrowed(c.as_str()))
                    .collect()
            }));
            ActionOutcome::Copy(text, copied())
        }
        GridAction::CopyCsv => ActionOutcome::Copy(crate::csv(&grid.headers(), &rows), copied()),
        GridAction::CopyJson => ActionOutcome::Copy(crate::json(&grid.headers(), &rows), copied()),
        GridAction::CopySqlInsert => match grid.sql_insert(&rows) {
            Some(sql) => ActionOutcome::Copy(sql, copied()),
            None => return Err("ui.grid_reason_results_only"),
        },
        GridAction::DeleteRows => match grid.delete_rows() {
            Some(note) => ActionOutcome::Note(note),
            None => return Err("ui.grid_reason_table_editor_only"),
        },
        GridAction::DuplicateRows => match grid.duplicate_rows() {
            Some(note) => ActionOutcome::Note(note),
            None => return Err("ui.grid_reason_table_editor_only"),
        },
        GridAction::ExportRows | GridAction::ExportRowsToTab => ActionOutcome::Export(
            crate::csv(&grid.headers(), &rows),
            t!("status.grid_exported_rows", count = count).to_string(),
        ),
        GridAction::SelectAll => {
            let ids = grid.shown_ids();
            grid.view_mut().selection_mut().replace(ids);
            ActionOutcome::Note(crate::selected(
                grid.view().selection().count(&grid.shown_ids()),
            ))
        }
        GridAction::ClearSelection => {
            grid.view_mut().selection_mut().clear();
            grid.view_mut().set_anchor(None);
            ActionOutcome::Note(String::new())
        }
    })
}

/// Apply `gesture` at shown row `row` and put the cursor there (T1032); a
/// grid that cannot select only moves its cursor.
pub fn select(grid: &mut dyn GridControl, gesture: Gesture, row: usize) {
    if grid.selectable() {
        let ids = grid.shown_ids();
        grid.view_mut().select_rows(gesture, row, &ids);
    }
    grid.set_cursor_row(row);
}

/// A Shift move from the keyboard (T1032): the cursor goes from `from` to
/// `to` and the selection extends from the anchor, which is `from` when
/// there was none.
pub fn extend_by_key(grid: &mut dyn GridControl, from: usize, to: usize) {
    if !grid.selectable() {
        grid.set_cursor_row(to);
        return;
    }
    let ids = grid.shown_ids();
    let anchored = grid.view().anchor().is_some_and(|a| ids.contains(&a));
    if !anchored {
        let from_id = ids.get(from).copied();
        grid.view_mut().set_anchor(from_id);
    }
    grid.view_mut().select_rows(Gesture::Extend, to, &ids);
    grid.set_cursor_row(to);
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
