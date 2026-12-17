//! The App side of the grids' pointer, context menu and kept column widths
//! (`vix-data-grid`, T1032 to T1034): mouse events go to the open grid
//! (Column View, the Table Editor, or the database results grid) through
//! one `vix_data_grid::Pointer`; the Menu key and Shift+F10 open the
//! grid's context menu at the cursor's row; each menu item is a `grid.*`
//! action id; widths set by hand are kept per file or query and saved
//! beside the session (`vix_session::GRID_WIDTHS_KEY`).

use std::collections::BTreeMap;
use std::time::Instant;

use vix_data_grid::{
    ActionOutcome, GridAction, GridCommand, GridControl, MENU, Pointer, PointerOutcome,
};
use vix_input::{KeyEvent, MouseEvent};

use super::App;
use super::context_menu::ContextEntry;
use super::edit_surface::EditSlot;

/// The pointer on the open grid and the widths kept per grid.
#[derive(Debug, Default)]
pub(crate) struct GridHost {
    /// The pointer's drag and last click.
    pointer: Pointer,
    /// Widths set by hand, by grid key (`table:`, `columns:` and a path,
    /// or `query:` and the statement).
    widths: BTreeMap<String, Vec<i64>>,
    /// The workspace the widths were read from the session for.
    loaded_for: Option<String>,
    /// The key of the grid whose kept widths were last applied.
    shown: Option<String>,
    /// The rows Export Selected Rows is asking where to write (T1052).
    pub(super) export: Option<super::grid_export::PendingExport>,
}

impl App {
    /// The open grid, topmost first: Column View, the Table Editor, then
    /// the database workbench's results grid.
    pub(crate) fn open_grid(&mut self) -> Option<&mut dyn GridControl> {
        if self.edit.column_view().is_some() {
            return self.edit.column_view_mut().map(as_grid);
        }
        if self.edit.edit_table().is_some() {
            return self.edit.edit_table_mut().map(as_grid);
        }
        self.db_grid()
    }

    /// The results grid, while the workbench shows it.
    #[cfg(feature = "sql")]
    fn db_grid(&mut self) -> Option<&mut dyn GridControl> {
        self.db
            .as_mut()
            .filter(|b| b.view == crate::db::View::Workbench)
            .map(as_grid)
    }

    /// Without the database workbench there is no results grid.
    #[cfg(not(feature = "sql"))]
    fn db_grid(&mut self) -> Option<&mut dyn GridControl> {
        // The stand-in `Browser` is never constructed, so this is `None`.
        self.db.as_mut().and(None)
    }

    /// The key the open grid's widths are kept under.
    fn open_grid_key(&self) -> Option<String> {
        let path = || {
            self.editor
                .active_tab()
                .and_then(|t| t.path.as_ref())
                .map(|p| p.display().to_string())
        };
        if self.edit.column_view().is_some() {
            return path().map(|p| format!("columns:{p}"));
        }
        if self.edit.edit_table().is_some() {
            return path().map(|p| format!("table:{p}"));
        }
        self.db_grid_key()
    }

    /// The results grid's key: its statement.
    #[cfg(feature = "sql")]
    fn db_grid_key(&self) -> Option<String> {
        self.db
            .as_ref()
            .and_then(crate::db::Browser::results_statement)
            .map(|sql| format!("query:{sql}"))
    }

    /// Without the database workbench there is no results grid.
    #[cfg(not(feature = "sql"))]
    fn db_grid_key(&self) -> Option<String> {
        self.db.as_ref().and(None)
    }

    /// Offer `mouse` to the open grid (T1032 to T1034); true when it took it.
    pub(super) fn grid_mouse(&mut self, mouse: MouseEvent) -> bool {
        let mut pointer = std::mem::take(&mut self.grid_host.pointer);
        let outcome = if let Some(grid) = self.open_grid() {
            pointer.on_mouse(grid, mouse, Instant::now())
        } else {
            pointer.reset();
            PointerOutcome::Ignored
        };
        self.grid_host.pointer = pointer;
        match outcome {
            PointerOutcome::Ignored => false,
            PointerOutcome::Menu { x, y } => {
                self.open_grid_menu(x, y);
                true
            }
            PointerOutcome::Note(note) => {
                self.status = note;
                true
            }
            _ => true,
        }
    }

    /// Whether a row drag on a grid is in progress, so the main loop ticks.
    #[must_use]
    pub fn grid_drag_active(&self) -> bool {
        self.grid_host.pointer.dragging()
    }

    /// Timer tick for a row drag held past a grid's edge: one more row.
    pub fn poll_grid_drag(&mut self) {
        if !self.grid_host.pointer.dragging() {
            return;
        }
        let mut pointer = std::mem::take(&mut self.grid_host.pointer);
        if let Some(grid) = self.open_grid() {
            pointer.tick(grid);
        } else {
            pointer.reset();
        }
        self.grid_host.pointer = pointer;
    }

    /// The Menu key or Shift+F10 in a grid: open its context menu at the
    /// cursor's row (T1033). True when `key` was one of them.
    pub(super) fn grid_menu_key(&mut self, key: &KeyEvent) -> bool {
        if vix_data_grid::command(key) != Some(GridCommand::ContextMenu) {
            return false;
        }
        self.open_grid_menu_at_cursor();
        true
    }

    /// Open the grid's context menu at its cursor's row.
    fn open_grid_menu_at_cursor(&mut self) {
        let Some(grid) = self.open_grid() else {
            self.status = t!("status.grid_none_open").to_string();
            return;
        };
        let view = grid.view();
        let at = grid
            .cursor_row()
            .and_then(|r| view.row_position(r))
            .or_else(|| view.row_position(view.visible_rows().start))
            .unwrap_or((0, 0));
        self.open_grid_menu(at.0, at.1);
    }

    /// Open the open grid's context menu at `(x, y)`: every item, those
    /// that cannot apply disabled with their reason.
    fn open_grid_menu(&mut self, x: u16, y: u16) {
        let Some(grid) = self.open_grid() else {
            return;
        };
        let entries: Vec<ContextEntry> = MENU
            .iter()
            .map(|item| match item {
                Some(action) => ContextEntry {
                    label: action.label(),
                    action: action.id(),
                    reason: vix_data_grid::refusal(&*grid, *action),
                },
                None => ContextEntry::SEPARATOR,
            })
            .collect();
        self.open_menu_with(entries, x, y);
    }

    /// The `grid.*` actions: the context menu's items and opening it.
    pub(super) fn run_grid_action(&mut self, action: &str) -> bool {
        let grid_action = match action {
            "grid.context_menu" => {
                self.open_grid_menu_at_cursor();
                return true;
            }
            "grid.copy_tsv" => GridAction::CopyTsv,
            "grid.copy_csv" => GridAction::CopyCsv,
            "grid.copy_json" => GridAction::CopyJson,
            "grid.copy_sql_insert" => GridAction::CopySqlInsert,
            "grid.delete_rows" => GridAction::DeleteRows,
            "grid.duplicate_rows" => GridAction::DuplicateRows,
            "grid.export_rows" => {
                self.ask_grid_export();
                return true;
            }
            "grid.export_rows_tab" => GridAction::ExportRowsToTab,
            "grid.select_all" => GridAction::SelectAll,
            "grid.clear_selection" => GridAction::ClearSelection,
            _ => return false,
        };
        self.run_grid(grid_action);
        true
    }

    /// Run a context-menu action on the open grid and show what it did.
    fn run_grid(&mut self, action: GridAction) {
        let Some(grid) = self.open_grid() else {
            self.status = t!("status.grid_none_open").to_string();
            return;
        };
        match vix_data_grid::run(grid, action) {
            Ok(ActionOutcome::Copy(text, note)) => self.grid_notes((Some(note), Some(text))),
            Ok(ActionOutcome::Export(text, note)) => {
                // The grid stays on its own tab (the Table Editor and Column
                // View save to the active one); the export waits beside it.
                let active = self.editor.active;
                self.editor.new_tab_with_content_as(&text, Some("rows.csv"));
                if self.edit.edit_table().is_some() || self.edit.column_view().is_some() {
                    self.editor.active = active;
                }
                self.status = note;
            }
            Ok(ActionOutcome::Note(note)) => {
                if !note.is_empty() {
                    self.status = note;
                }
            }
            Ok(_) => {}
            Err(reason) => self.status = t!(reason).to_string(),
        }
    }

    /// Keep the open grid's widths set by hand (T1034): a grid shown anew
    /// gets the widths kept for its file or query; afterwards each change
    /// is kept. Called every loop iteration.
    pub(super) fn sync_grid_widths(&mut self) {
        let Some(key) = self.open_grid_key() else {
            self.grid_host.shown = None;
            return;
        };
        self.load_grid_widths();
        if self.grid_host.shown.as_deref() != Some(key.as_str()) {
            let kept = self.grid_host.widths.get(&key).cloned();
            if let (Some(kept), Some(grid)) = (kept, self.open_grid()) {
                grid.keep_widths(&kept);
            }
            self.grid_host.shown = Some(key);
            return;
        }
        let Some(current) = self.open_grid().map(|g| g.kept_widths()) else {
            return;
        };
        let set = current.iter().any(|w| *w != 0);
        let known = self.grid_host.widths.get(&key);
        if known != Some(&current) && (set || known.is_some()) {
            self.grid_host.widths.insert(key, current);
        }
    }

    /// Read the kept widths from the session, once per workspace.
    fn load_grid_widths(&mut self) {
        let root = self.session_key();
        if self.grid_host.loaded_for.as_deref() == Some(root.as_str()) {
            return;
        }
        let records = match &self.session_path {
            Some(path) => crate::session::Session::grid_widths_from(path, &root),
            None => crate::session::Session::grid_widths(&root),
        };
        self.grid_host.widths = records.into_iter().map(|r| (r.key, r.widths)).collect();
        self.grid_host.loaded_for = Some(root);
    }

    /// Save the kept widths beside the session (with the bookmarks). A run
    /// that never read them leaves the saved ones alone.
    pub(super) fn store_grid_widths(&self) -> Result<(), confy::ConfyError> {
        let root = self.session_key();
        if self.grid_host.loaded_for.as_deref() != Some(root.as_str()) {
            return Ok(());
        }
        let records: Vec<crate::session::GridWidthsRecord> = self
            .grid_host
            .widths
            .iter()
            .map(|(k, w)| crate::session::GridWidthsRecord::new(k.clone(), w.clone()))
            .collect();
        match &self.session_path {
            Some(path) => crate::session::Session::record_grid_widths_to(path, &root, &records),
            None => crate::session::Session::record_grid_widths(&root, &records),
        }
    }

    /// Route a key to the open Column View, the Menu key and Shift+F10
    /// opening its context menu first.
    pub(super) fn column_view_grid_key(&mut self, key: KeyEvent) {
        if !self.grid_menu_key(&key) {
            self.column_view_key(key);
        }
    }
}

/// A grid as the shared controls see it.
fn as_grid<G: GridControl>(grid: &mut G) -> &mut dyn GridControl {
    grid
}

#[cfg(test)]
mod tests;
