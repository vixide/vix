//! One row-and-column grid view for Vix's tables (T1029).
//!
//! The Table Editor (`vix-edit-table`), Org Column View (`vix-column-view`)
//! and the database results grid (`vix-db`) each implement the small
//! [`GridSource`] trait (row and column counts, a header, a cell, whether it
//! can be edited, and a revision it bumps when a cell changes); a [`View`]
//! kept beside each grid owns everything about showing it: the column widths,
//! the vertical and horizontal scroll offsets (remembered between frames),
//! which rows and columns are visible, and drawing the header, the cells, the
//! cursor or row selection, the sort marker and the edit buffer into a
//! `ratatui` buffer.
//!
//! **Virtual scrolling.** A frame reads only the rows it shows. Column widths
//! come from the header, a bounded sample (the first [`SAMPLE_ROWS`] rows,
//! read once per revision) and the rows on screen: a wider cell scrolling into
//! view widens its column, and scrolling never narrows one. A new revision
//! re-samples, so an edit that shortens the widest cell can narrow it again.
//!
//! Cells are measured, padded and cut by display width, never splitting a
//! grapheme cluster, with a cut cell ending in [`ELLIPSIS`] (T1028; see
//! [`fit`]). Owning spec: `crates/vix-data-grid/spec/index.md`.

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

mod control;
mod export;
mod keys;
mod notes;
mod pointer;
mod rows;
mod selection;
mod summary;
mod text;
mod view;

// Shared workspace i18n (see the vix_i18n crate): the status-line text the
// grids share is translated here.
#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

use std::borrow::Cow;

pub use control::{
    ACTIONS, ActionOutcome, GridAction, GridControl, MENU, Surface, extend_by_key, refusal, run,
    select,
};
pub use export::{csv, json, tsv_file};
pub use keys::{Binding, GridCommand, GridKey, KEYS, command, moved};
pub use notes::{
    Refusal, copied, not_found, one_sort_key, refused, rows_deleted, rows_duplicated, selected,
};
pub use pointer::{DOUBLE_CLICK, Pointer, PointerOutcome};
pub use ratatui_core::buffer::Buffer;
pub use ratatui_core::layout::Rect;
pub use ratatui_core::style::Style;
pub use rows::{
    add_sort_key, compare_cells, cycle_sort, cycle_sort_keys, find, last_index, position_of,
    row_matches, sort_rows, sort_rows_by, tsv, visible_rows, visible_rows_by,
};
pub use selection::{HeaderCheck, RowId, Selection, SelectionCount};
pub use summary::{Summary, Tally};
pub use text::{ELLIPSIS, display_width, fit};
pub use view::{CheckHit, Gesture, HeaderHit, MIN_HAND_WIDTH, View};

/// How many leading rows are read, once per revision, to size the columns.
pub const SAMPLE_ROWS: usize = 64;

/// The header marker of a column sorted ascending.
pub const SORT_ASCENDING: &str = "\u{25b2}";

/// The header marker of a column sorted descending.
pub const SORT_DESCENDING: &str = "\u{25bc}";

/// How wide one column is drawn.
///
/// An automatic column is as wide as its widest measured cell or header,
/// held to `min..=max`; a fixed column (Column View's declared `%25ITEM`) is
/// `fixed` wide. Either way `delta` (Column View's `<`/`>` resizing) is
/// added after, and the result is held to `min..=max` (GRID-F2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnWidth {
    /// The narrowest the column is drawn.
    pub min: usize,
    /// The widest the column is drawn.
    pub max: usize,
    /// A declared width that replaces the measured one.
    pub fixed: Option<usize>,
    /// Columns added to (or, negative, taken from) the width.
    pub delta: i32,
}

impl ColumnWidth {
    /// An automatic width held to `min..=max`, with no adjustment.
    #[must_use]
    pub const fn auto(min: usize, max: usize) -> Self {
        ColumnWidth {
            min,
            max,
            fixed: None,
            delta: 0,
        }
    }
}

impl Default for ColumnWidth {
    /// The Table Editor's band: 3 to 24 columns.
    fn default() -> Self {
        ColumnWidth::auto(3, 24)
    }
}

/// The row the cursor is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorRow {
    /// The pinned header row (the Table Editor's first row is its header and
    /// can be edited).
    Header,
    /// A data row, counted from 0 below the header.
    Data(usize),
}

/// The cell the grid's cursor is on; the view keeps it in sight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// The cursor's row.
    pub row: CursorRow,
    /// The cursor's column.
    pub col: usize,
}

/// What the cursor highlights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Highlight {
    /// Nothing (an unfocused pane); the view still follows the cursor.
    None,
    /// The one cell under the cursor (Table Editor, Column View).
    #[default]
    Cell,
    /// The cursor's whole row and its column's header (the results grid).
    Row,
}

/// The column a grid is sorted by, marked in its header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortMark {
    /// The sorted column.
    pub col: usize,
    /// Ascending (`true`) or descending.
    pub ascending: bool,
}

/// How the checkbox column draws its boxes (T1031).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CheckGlyphs {
    /// `[ ]`, `[x]` and `[-]`, which every font has: how Vix draws its other
    /// checkboxes (Git staging, the schema compare).
    #[default]
    Brackets,
    /// `☐`, `☑` and `⊟`, one column each, for a host whose font has them.
    Ballot,
}

impl CheckGlyphs {
    /// The box for a row (`checked`) or the header in state `state`.
    #[must_use]
    pub fn glyph(self, state: HeaderCheck) -> &'static str {
        match (self, state) {
            (CheckGlyphs::Brackets, HeaderCheck::Empty) => "[ ]",
            (CheckGlyphs::Brackets, HeaderCheck::Checked) => "[x]",
            (CheckGlyphs::Brackets, HeaderCheck::Partial) => "[-]",
            (CheckGlyphs::Ballot, HeaderCheck::Empty) => "\u{2610}",
            (CheckGlyphs::Ballot, HeaderCheck::Checked) => "\u{2611}",
            (CheckGlyphs::Ballot, HeaderCheck::Partial) => "\u{229f}",
        }
    }

    /// How many terminal columns a box takes.
    #[must_use]
    pub fn width(self) -> usize {
        match self {
            CheckGlyphs::Brackets => 3,
            CheckGlyphs::Ballot => 1,
        }
    }
}

/// The styles and highlight a host draws a grid with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// Ordinary cells and the gaps between columns.
    pub base: Style,
    /// Header cells.
    pub header: Style,
    /// The highlighted cell, row or header cell.
    pub selected: Style,
    /// What the cursor highlights.
    pub highlight: Highlight,
}

/// The rows and columns a grid shows: the small trait each grid implements.
///
/// `cell` is the only per-row read; the view calls it for the rows on screen
/// and, once per [`GridSource::revision`], for the first [`SAMPLE_ROWS`].
pub trait GridSource {
    /// Number of data rows (not counting the header).
    fn row_count(&self) -> usize;
    /// Number of columns.
    fn col_count(&self) -> usize;
    /// The header text of column `col`.
    fn header(&self, col: usize) -> Cow<'_, str>;
    /// The text of data row `row`, column `col` (`""` when out of range).
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str>;
    /// Whether the grid's cells can be edited in place.
    fn editable(&self) -> bool;
    /// A number the grid changes whenever a cell, row or column changes, so
    /// the view re-samples its column widths.
    fn revision(&self) -> u64;
    /// The cursor, when the grid has one.
    fn cursor(&self) -> Option<Cursor> {
        None
    }
    /// The text being typed into the cursor's cell, drawn in its place.
    fn edit_buffer(&self) -> Option<&str> {
        None
    }
    /// The sorted column, marked in the header.
    fn sort(&self) -> Option<SortMark> {
        None
    }
    /// Every sort key, first deciding first (T1034); with more than one,
    /// each header's marker is numbered. By default the one [`Self::sort`].
    fn sort_keys(&self) -> Vec<SortMark> {
        self.sort().into_iter().collect()
    }
    /// How wide column `col` is drawn.
    fn column_width(&self, _col: usize) -> ColumnWidth {
        ColumnWidth::default()
    }
    /// A style for one cell in place of the [`Look`]'s, for a grid that
    /// colors rows (the results grid's staged changes and plan marks).
    /// `selected` says whether the cursor highlights the cell.
    fn cell_style(&self, _row: usize, _col: usize, _selected: bool) -> Option<Style> {
        None
    }
    /// Whether the grid draws the checkbox column before its first column
    /// (T1031); the boxes show the [`View`]'s [`Selection`].
    fn checkboxes(&self) -> bool {
        false
    }
    /// The stable id of shown row `row`, which the selection keeps (by
    /// default its position, for a grid whose rows never move).
    fn row_id(&self, row: usize) -> RowId {
        RowId::try_from(row).unwrap_or(RowId::MAX)
    }
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or`).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}
