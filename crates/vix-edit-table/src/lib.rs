//! The table editor: a spreadsheet-like grid for viewing and editing delimited
//! data (CSV/TSV) as rows and columns.
//!
//! Vix's Tools menu offers an *Edit Table* command that parses the active buffer as
//! CSV or TSV (per the file extension) into a rectangular grid. The first row is
//! treated as the header. The user navigates a cell cursor with the arrow keys
//! (or `h`/`j`/`k`/`l`), edits a cell in place, inserts and deletes rows and
//! columns, sorts by the current column, and searches across all cells. Saving
//! serializes the grid back to delimited text.
//!
//! This crate is self-contained and host-agnostic: it owns the grid data,
//! the cursor, the edit/find buffers, and an undo/redo history, and it
//! interprets key events itself (returning an [`Outcome`] telling the host
//! when to close or save). The host (`App` in the root `vix` crate) only
//! renders the grid, syncs the visible scroll window, and acts on the
//! returned outcome, the copied text ([`Grid::take_copy`]) and the status
//! note ([`Grid::take_status`]).
//!
//! Moving, paging, sorting, filtering, finding, column widths, copying and
//! row selection use the key table every grid shares
//! (`vix_data_grid::KEYS`, T1030, T1031). A sort and a filter change what
//! is shown, not the stored order; saving writes the rows in the order
//! shown, sort included, and a filter never drops a row.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use std::collections::HashMap;

use vix_data_grid::{RowId, SortMark, View};

mod control;
mod dialect;
mod grid_keys;
mod grid_source;

use dialect::{Columns, Dialect, Row, RowForm};

/// The index of the last of `len` items; with none, 0.
fn last_index(len: usize) -> usize {
    sub_or(len, 1, 0)
}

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

/// What the host should do after the grid handled a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The key was handled internally; nothing further for the host to do.
    Consumed,
    /// The user asked to close the table editor (Esc/`q` in normal mode).
    Close,
    /// The user asked to save (Ctrl+S); the host should persist the grid.
    Save,
}

/// The current interaction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Navigating the cell cursor and issuing commands.
    Normal,
    /// Editing the current cell; keystrokes go to the edit buffer.
    Edit,
    /// Typing the filter after `/`; the rows shown follow each keystroke.
    Filter,
}

/// A point-in-time snapshot of the grid for undo/redo.
#[derive(Clone)]
struct Snapshot {
    /// The grid cells, row-major.
    rows: Vec<Vec<String>>,
    /// Each row's id.
    ids: Vec<RowId>,
    /// Each column's id.
    cols: Vec<u64>,
    /// Cursor row.
    row: usize,
    /// Cursor column.
    col: usize,
}

/// Maximum number of undo steps retained.
const HISTORY_CAP: usize = 200;

/// A spreadsheet-like grid of string cells with a cell cursor and edit history.
pub struct Grid {
    /// Cells, rectangular (every row has the same length). Row 0 is the header.
    rows: Vec<Vec<String>>,
    /// Each stored row's id, the header's included, kept through a sort, a
    /// filter, an insert, a delete and an undo, so the row selection
    /// follows its rows (T1031).
    ids: Vec<RowId>,
    /// The id the next new row gets.
    next_id: RowId,
    /// The data rows shown, in order: indices into `rows` counted after
    /// the header (T1030).
    order: Vec<usize>,
    /// The filter typed after `/`; also what `n` and `N` find.
    filter: String,
    /// The sort keys shown, first deciding first (`s` cycles the first,
    /// `S` and Shift+click on a header add more, T1034).
    sorts: Vec<SortMark>,
    /// Text the last copy key put up for the host's clipboard.
    copied: Option<String>,
    /// A note for the host's status line.
    status: Option<String>,
    /// The file's delimiter, byte order mark, line breaks and quoting (T1120).
    dialect: Dialect,
    /// How each row was read, by id, so a field not edited is written back.
    forms: HashMap<RowId, RowForm>,
    /// Each column's id, kept through inserts and deletes: below `width`,
    /// the column it was in the file.
    cols: Vec<u64>,
    /// The id the next new column gets.
    next_col: u64,
    /// How many columns the file had.
    width: u64,
    /// The cursor's shown row: 0 is the header, `n` the `n`th shown data row.
    row: usize,
    /// Selected column index, `0..cols`.
    col: usize,
    /// What the grid shows: the remembered scroll offsets and column widths
    /// (`vix-data-grid`, T1029). Its data rows are this grid's rows after the
    /// header.
    view: View,
    /// Bumped on every change to a cell, row or column, so the view measures
    /// the columns again.
    revision: u64,
    /// Whether the grid has unsaved changes.
    dirty: bool,
    /// Current interaction mode.
    mode: Mode,
    /// Edit buffer, valid while editing a cell.
    edit_buf: String,
    /// Undo history (most recent last).
    undo: Vec<Snapshot>,
    /// Redo history (most recent last).
    redo: Vec<Snapshot>,
}

impl Grid {
    /// Build a grid from delimited `text`. `tsv` selects tab-separated fields
    /// without quoting; otherwise RFC 4180 quoting with the delimiter the
    /// text uses (`,`, `;`, tab or `|`). The grid is normalized to a
    /// rectangle (short rows are padded with empty cells) and always has at
    /// least one row and one column.
    #[must_use]
    pub fn from_text(text: &str, tsv: bool) -> Self {
        let (dialect, read) = dialect::read(text, tsv);
        let mut rows: Vec<Vec<String>> = read.iter().map(RowForm::values).collect();
        normalize(&mut rows);
        let count = RowId::try_from(rows.len()).unwrap_or(RowId::MAX);
        let forms = (0..).zip(read).collect();
        let width = u64::try_from(rows.first().map_or(0, Vec::len)).unwrap_or(u64::MAX);
        let mut grid = Grid {
            ids: (0..count).collect(),
            next_id: count,
            order: Vec::new(),
            filter: String::new(),
            sorts: Vec::new(),
            copied: None,
            status: None,
            rows,
            dialect,
            forms,
            cols: (0..width).collect(),
            next_col: width,
            width,
            row: 0,
            col: 0,
            view: View::new(),
            revision: 0,
            dirty: false,
            mode: Mode::Normal,
            edit_buf: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        };
        grid.reorder(None);
        grid
    }

    /// Number of rows shown, the header included (every row when no filter
    /// is set).
    #[must_use]
    pub fn row_count(&self) -> usize {
        add_or(self.order.len(), 1, usize::MAX)
    }

    /// Number of columns.
    #[must_use]
    pub fn col_count(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    /// The cell at shown row `r` (0 is the header) and column `c`, or `""`
    /// when out of range.
    #[must_use]
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.stored(r)
            .and_then(|s| self.rows.get(s))
            .and_then(|row| row.get(c))
            .map_or("", String::as_str)
    }

    /// The index into `rows` of shown row `r` (0 is the header).
    fn stored(&self, r: usize) -> Option<usize> {
        match r.checked_sub(1) {
            None => Some(0),
            Some(n) => self.order.get(n)?.checked_add(1),
        }
    }

    /// Show the rows the filter keeps, in the sort's order, and put the
    /// cursor back on the row with id `keep` when it is still shown.
    fn reorder(&mut self, keep: Option<RowId>) {
        let data = self.rows.get(1..).unwrap_or_default();
        self.order = vix_data_grid::visible_rows_by(
            data.len(),
            self.col_count(),
            &self.filter,
            &self.sorts,
            |r, c| {
                std::borrow::Cow::Borrowed(
                    data.get(r)
                        .and_then(|row| row.get(c))
                        .map_or("", String::as_str),
                )
            },
        );
        if let Some(id) = keep
            && let Some(at) = self.ids.iter().position(|i| *i == id)
            && let Some(n) = at.checked_sub(1)
            && let Some(pos) = vix_data_grid::position_of(&self.order, n)
        {
            self.row = add_or(pos, 1, usize::MAX);
        }
        self.row = self.row.min(self.order.len());
        self.col = self.col.min(last_index(self.col_count()));
    }

    /// The id of the cursor's row (the header's when on it).
    fn cursor_id(&self) -> Option<RowId> {
        self.stored(self.row).and_then(|s| self.ids.get(s)).copied()
    }

    /// The selected row index.
    #[must_use]
    pub fn row(&self) -> usize {
        self.row
    }

    /// The selected column index.
    #[must_use]
    pub fn col(&self) -> usize {
        self.col
    }

    /// The first visible row (vertical scroll offset), counted with the
    /// header as row 0, so the body starts at row 1 or later.
    #[must_use]
    pub fn row_scroll(&self) -> usize {
        let count = self.row_count();
        if count <= 1 {
            count
        } else {
            add_or(self.view.row_scroll(), 1, usize::MAX)
        }
    }

    /// The first visible column (horizontal scroll offset).
    #[must_use]
    pub fn col_scroll(&self) -> usize {
        self.view.col_scroll()
    }

    /// Whether the grid has unsaved edits.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Whether a cell is currently being edited.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        matches!(self.mode, Mode::Edit)
    }

    /// Whether the filter (`/`) is being typed.
    #[must_use]
    pub fn is_finding(&self) -> bool {
        matches!(self.mode, Mode::Filter)
    }

    /// The in-progress edit text (valid while [`Grid::is_editing`]).
    #[must_use]
    pub fn edit_buffer(&self) -> &str {
        &self.edit_buf
    }

    /// The filter text: what `/` is typing, or typed, and what `n` and
    /// `N` find.
    #[must_use]
    pub fn find_buffer(&self) -> &str {
        &self.filter
    }

    /// Serialize the grid back to delimited text in the source's own dialect,
    /// its rows in the order shown: a sort applies, a filter drops nothing.
    /// An unchanged grid gives back the input, character for character.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut order: Vec<usize> = (1..self.rows.len()).collect();
        if !self.sorts.is_empty() {
            let data = self.rows.get(1..).unwrap_or_default();
            let mut sorted: Vec<usize> = (0..data.len()).collect();
            vix_data_grid::sort_rows_by(&mut sorted, &self.sorts, |r, c| {
                std::borrow::Cow::Borrowed(
                    data.get(r)
                        .and_then(|row| row.get(c))
                        .map_or("", String::as_str),
                )
            });
            order = sorted
                .into_iter()
                .filter_map(|r| r.checked_add(1))
                .collect();
        }
        let rows: Vec<Row<'_>> = std::iter::once(0)
            .chain(order)
            .filter_map(|s| {
                Some(Row {
                    cells: self.rows.get(s)?,
                    form: self.ids.get(s).and_then(|id| self.forms.get(id)),
                })
            })
            .collect();
        let columns = Columns {
            ids: &self.cols,
            width: self.width,
        };
        self.dialect.write(&rows, &columns)
    }

    /// Mark the grid as saved (called by the host after a successful write).
    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    /// Adjust the vertical scroll so the selected data row stays within the body
    /// window of `height` rows. Row 0 is a pinned header rendered separately, so
    /// the body always starts at row 1 or later. Called before drawing.
    pub fn ensure_row_visible(&mut self, height: usize) {
        let data_rows = self.order.len();
        // On the header the body keeps its place, held to the last full window.
        let cursor = self.row.checked_sub(1).unwrap_or(self.view.row_scroll());
        self.view.follow_row(cursor, height, data_rows);
    }

    /// Set the horizontal scroll, never past the selected column. Drawing
    /// moves it again when the selected column does not fit.
    pub fn set_col_scroll(&mut self, first_visible: usize) {
        self.view
            .set_col_scroll(first_visible.min(self.col.min(last_index(self.col_count()))));
    }

    /// Interpret a key event, mutating the grid, and report what the host should
    /// do next. `page` is the number of rows to move for `PageUp`/`PageDown`.
    pub fn handle_key(&mut self, key: KeyEvent, page: usize) -> Outcome {
        // Ctrl+S saves from any mode, committing an in-progress edit first.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if self.mode == Mode::Edit {
                self.commit_edit();
            }
            return Outcome::Save;
        }
        match self.mode {
            Mode::Edit => self.edit_key(key),
            Mode::Filter => self.filter_key(key),
            Mode::Normal => return self.normal_key(key, page),
        }
        Outcome::Consumed
    }

    /// Handle a key while editing a cell.
    fn edit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => {
                self.commit_edit();
                self.move_down();
            }
            KeyCode::Tab => {
                self.commit_edit();
                self.move_right();
            }
            KeyCode::Esc => self.mode = Mode::Normal,
            KeyCode::Backspace => {
                self.edit_buf.pop();
            }
            KeyCode::Char(c) => self.edit_buf.push(c),
            _ => {}
        }
    }

    /// Handle a key in normal (navigation/command) mode.
    fn normal_key(&mut self, key: KeyEvent, page: usize) -> Outcome {
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if alt {
            self.structural_key(key.code);
            return Outcome::Consumed;
        }
        if let Some(command) = vix_data_grid::command(&key) {
            self.grid_command(command, page);
            return Outcome::Consumed;
        }
        match key.code {
            KeyCode::Enter | KeyCode::F(2) => self.begin_edit(),
            KeyCode::Delete => self.clear_cell(),
            KeyCode::Char('u') => self.undo(),
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => self.redo(),
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Close,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Handle an Alt+key structural command (insert/delete rows and columns).
    fn structural_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Up => self.insert_row(false),
            KeyCode::Down => self.insert_row(true),
            KeyCode::Left => self.insert_col(self.col),
            KeyCode::Right => self.insert_col(add_or(self.col, 1, usize::MAX)),
            KeyCode::Delete => self.delete_row(),
            KeyCode::Backspace => self.delete_col(),
            _ => {}
        }
    }

    // ----- cursor movement --------------------------------------------------

    /// Move the cursor down one row, stopping at the bottom.
    fn move_down(&mut self) {
        let next = add_or(self.row, 1, usize::MAX);
        if next < self.row_count() {
            self.row = next;
        }
    }

    /// Move the cursor right one column, stopping at the last.
    fn move_right(&mut self) {
        let next = add_or(self.col, 1, usize::MAX);
        if next < self.col_count() {
            self.col = next;
        }
    }

    // ----- editing ----------------------------------------------------------

    /// Begin editing the current cell, seeding the buffer with its contents.
    fn begin_edit(&mut self) {
        self.edit_buf = self.cell(self.row, self.col).to_string();
        self.mode = Mode::Edit;
    }

    /// Commit the edit buffer into the current cell as one undo step.
    fn commit_edit(&mut self) {
        let text = std::mem::take(&mut self.edit_buf);
        self.mode = Mode::Normal;
        if self.cell(self.row, self.col) == text {
            return;
        }
        self.push_undo();
        let keep = self.cursor_id();
        if let Some(cell) = self
            .stored(self.row)
            .and_then(|s| self.rows.get_mut(s))
            .and_then(|r| r.get_mut(self.col))
        {
            *cell = text;
            self.changed();
            self.reorder(keep);
        }
    }

    /// Clear the current cell (set it to empty) as one undo step.
    fn clear_cell(&mut self) {
        if self.cell(self.row, self.col).is_empty() {
            return;
        }
        self.push_undo();
        let keep = self.cursor_id();
        if let Some(cell) = self
            .stored(self.row)
            .and_then(|s| self.rows.get_mut(s))
            .and_then(|r| r.get_mut(self.col))
        {
            cell.clear();
            self.changed();
            self.reorder(keep);
        }
    }

    // ----- structural edits -------------------------------------------------

    /// Insert an empty row above the cursor's row (`below` false) or below
    /// it, as one undo step. The new row has a new id, and a filter is
    /// cleared so it is shown.
    fn insert_row(&mut self, below: bool) {
        self.push_undo();
        let cols = self.col_count().max(1);
        let here = self.stored(self.row).unwrap_or(self.rows.len());
        let at = (if below { add_or(here, 1, here) } else { here }).min(self.rows.len());
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(self.next_id);
        self.rows.insert(at, vec![String::new(); cols]);
        self.ids.insert(at.min(self.ids.len()), id);
        self.filter.clear();
        self.changed();
        if at == 0 {
            self.row = 0;
        }
        self.reorder(Some(id));
    }

    /// Delete the current row, keeping at least one row, as one undo step;
    /// a selected row leaves the selection.
    fn delete_row(&mut self) {
        let Some(at) = self.stored(self.row).filter(|_| self.rows.len() > 1) else {
            return;
        };
        self.push_undo();
        self.rows.remove(at);
        if at < self.ids.len() {
            self.ids.remove(at);
        }
        let ids = &self.ids;
        self.view.selection_mut().retain(|id| ids.contains(&id));
        self.changed();
        self.reorder(None);
    }

    /// Insert an empty column at index `at` (clamped), as one undo step.
    fn insert_col(&mut self, at: usize) {
        self.push_undo();
        let at = at.min(self.col_count());
        for row in &mut self.rows {
            row.insert(at.min(row.len()), String::new());
        }
        self.cols.insert(at.min(self.cols.len()), self.next_col);
        self.next_col = self.next_col.checked_add(1).unwrap_or(self.next_col);
        self.col = at;
        self.changed();
        self.sorts.clear();
        self.reorder(self.cursor_id());
    }

    /// Delete the current column, keeping at least one column, as one undo step.
    fn delete_col(&mut self) {
        if self.col_count() <= 1 {
            return;
        }
        self.push_undo();
        let c = self.col;
        for row in &mut self.rows {
            if c < row.len() {
                row.remove(c);
            }
        }
        if c < self.cols.len() {
            self.cols.remove(c);
        }
        self.col = self.col.min(last_index(self.col_count()));
        self.changed();
        self.sorts.clear();
        self.reorder(self.cursor_id());
    }

    // ----- undo/redo --------------------------------------------------------

    /// Capture the current grid state onto the undo stack and clear redo.
    fn push_undo(&mut self) {
        // Delegates to `vix-capped-stack` (Run H, T525) -- this crate and
        // four siblings used to each hand-roll this identical clamp.
        let snap = self.snapshot();
        vix_capped_stack::push_capped(&mut self.undo, snap, HISTORY_CAP);
        self.redo.clear();
    }

    /// A snapshot of the current grid + cursor.
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            rows: self.rows.clone(),
            ids: self.ids.clone(),
            cols: self.cols.clone(),
            row: self.row,
            col: self.col,
        }
    }

    /// Restore `snap` into the grid and return the prior state for the other stack.
    fn restore(&mut self, snap: Snapshot) -> Snapshot {
        let prior = self.snapshot();
        self.rows = snap.rows;
        self.ids = snap.ids;
        self.cols = snap.cols;
        self.row = snap.row;
        self.col = snap.col;
        self.changed();
        self.reorder(None);
        prior
    }

    /// Undo the most recent change.
    fn undo(&mut self) {
        if let Some(snap) = self.undo.pop() {
            let prior = self.restore(snap);
            self.redo.push(prior);
        }
    }

    /// Redo the most recently undone change.
    fn redo(&mut self) {
        if let Some(snap) = self.redo.pop() {
            let prior = self.restore(snap);
            self.undo.push(prior);
        }
    }
}

/// Pad every row to the width of the widest row so the grid is rectangular, and
/// guarantee at least one row and one column.
fn normalize(rows: &mut Vec<Vec<String>>) {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    for row in rows.iter_mut() {
        if row.len() < width {
            row.resize(width, String::new());
        }
    }
}

#[cfg(test)]
mod tests;
