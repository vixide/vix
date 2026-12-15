# Data grid (vix-data-grid)

**Status:** Shipped (T1028, T1029). One row-and-column grid view for Vix's
tables: display-width cell fitting, remembered scroll offsets, sampled column
widths and virtual scrolling, drawn over a small trait each grid implements.

It is shared by Vix's three grids: the Table Editor (`vix-edit-table`, Edit → Mode → Edit
Table), Org Column View (`vix-column-view`, `org.column_view`) and the
database results grid (`vix-db`, the workbench's results pane). Each grid
implements the small `GridSource` trait; a `View` kept beside it owns the
column widths, the scroll offsets, the visible rows and columns, and drawing
the header, cells, cursor or row selection, sort marker and edit buffer. The
crate has no action ids or menu items of its own: the grids keep their keys
(unifying them is T1030).

## The trait

| Method | Meaning |
| --- | --- |
| `row_count`, `col_count` | data rows (the header is not a row) and columns |
| `header(col)`, `cell(row, col)` | the text; `cell` is the only per-row read |
| `editable` | whether cells can be edited in place |
| `revision` | a number the grid changes when a cell, row or column changes |
| `cursor` | the cursor's row (`Header` or `Data(n)`) and column, kept in view |
| `edit_buffer` | text being typed into the cursor's cell, drawn in its place |
| `sort` | the sorted column, marked `▲` or `▼` before its header |
| `column_width(col)` | the column's band, declared width and adjustment |
| `cell_style(row, col, selected)` | a style replacing the host's, for grids that color rows |

The last five have defaults (no cursor, no edit, no sort, a 3 to 24 band,
the host's styles).

| Grid | Implemented by | Header | Highlight | Band |
| --- | --- | --- | --- | --- |
| Table Editor | `vix_edit_table::Grid` | the table's first row, editable | the cell | 3..=24 |
| Column View | `vix_column_view::ColumnView` | each column's title or property | the cell | 3..=40, a declared `%25ITEM` width fixed, `<`/`>` adjust |
| Results grid | `DbCells` in `tui/src/ui/db/grid.rs` | the result's column names, sort marker | the row and its column's header, when the pane has focus | 1..=24, a plan tree's first column 1..=60 |

## Measuring by display width (T1028)

Cells are measured, padded and cut in terminal columns (`unicode-width`),
never in characters: a CJK character or most emoji take two columns, a
combining mark or a zero-width joiner none. Cutting walks extended grapheme
clusters (`unicode-segmentation`), so it never splits a wide character, a
base from its combining marks, or a zero-width-joiner emoji sequence. A cut
cell ends in `…`; when a wide cluster would straddle the cut it is left out
and the gap padded, so a cell is always exactly its column's width and the
next column stays aligned. A control character (a tab or line break inside
a quoted CSV cell) is drawn as one space, so a cell stays on its row.

## Virtual scrolling (T1029)

A frame reads only the rows it shows: each visible cell once, used both to
measure and to draw. Column widths come from:

1. the header (read every frame; it is not a row);
2. a bounded sample, the first `SAMPLE_ROWS` (64) rows, read once per
   revision;
3. the visible rows of every frame, which widen a column when a wider cell
   scrolls into view.

Scrolling never narrows a column. The widths are cached on the grid's
revision: an edit, an undo, a sort or a structural change bumps it (Table
Editor), rebuilding the table bumps it (Column View), and the results grid
derives it from its result set, length, filter, sort and staged edits
(`results_revision`: its fields are public, so it cannot count its own
changes). A new revision measures again, so an edit that shortens the
widest cell can narrow its column.

The vertical and horizontal offsets are remembered between frames. A frame
moves them only to bring the cursor into view: up or down to the cursor's
row, never past the last full window; left to the cursor's column, or right
until the columns from the first shown through the cursor's fit. So Column
View no longer recomputes its horizontal offset from zero every frame. The
results grid's public `Grid::scroll` and `Grid::col_off` mirror the view's
offsets both ways, for callers that read or set them. Only whole columns are
drawn, except a first column wider than the pane, which is cut.

The TUI draws a scrollbar in the last column of the rows when they overflow
(`tui/src/ui/edit_surfaces/data_grid.rs::draw_grid`), placed by the first visible row in
the whole row count.

## Layering

Drawing lives in this crate, over `ratatui-core` (as `vix-editor-core`
draws the editor widget): the host passes a `Look` (base, header and
selected styles, and what the cursor highlights) and a buffer area. The App
shell keeps only the frame around a grid (border, title, status line,
scrollbar) and its theme's styles. The crate knows no grid: it reaches
neither `vix-edit-table`, `vix-column-view` nor `vix-db`; they depend on it.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests,
denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`,
`as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3).
Declared figures, all screen geometry in terminal columns or rows:

| Figure | Declared fallback | Why it is correct |
| --- | --- | --- |
| GRID-F1 display width of a cell | `usize::MAX` when the sum does not fit | no string in memory is that wide; the column is cut to its band |
| GRID-F2 column width | held to the column's `min..=max` band after the adjustment; an adjustment past either end is that end | a bound of a computed layout figure, not of input |
| GRID-F3 scroll offsets | at most the last full window (rows) and the last column; a sum past `usize::MAX` is the top | nothing exists past the last row or column |
| GRID-F4 screen position | a step past the pane's right edge stops at the edge | nothing is drawn off screen |

## Code

- `crates/vix-data-grid/src/lib.rs::GridSource`, `ColumnWidth`, `Cursor`,
  `Look`, `SortMark`
- `crates/vix-data-grid/src/text.rs::fit` and `display_width` (T1028)
- `crates/vix-data-grid/src/view.rs::View` (`render`, `follow_row`)
- `crates/vix-edit-table/src/grid_source.rs` (`Grid::draw`, its `GridSource` impl)
- `crates/vix-column-view/src/grid_source.rs` (`ColumnView::draw`, its `GridSource` impl)
- `tui/src/ui/db/grid.rs::DbCells`, `tui/src/ui/edit_surfaces/data_grid.rs::draw_grid`

## Tests

- Display width, cutting and grapheme clusters (CJK, emoji, a combining
  mark, a zero-width-joiner sequence, control characters):
  `crates/vix-data-grid/src/text.rs::emoji_combining_marks_and_zwj_sequences_stay_whole`,
  `crates/vix-data-grid/src/text.rs::cjk_is_two_columns_and_never_split`.
- A CJK column beside an ASCII column, drawn by each grid (written failing
  first, T1028):
  `tui/src/ui/edit_surfaces.rs::table_editor_measures_cells_by_display_width`,
  `tui/src/ui/edit_surfaces.rs::column_view_measures_cells_by_display_width`,
  `tui/src/ui/db.rs::the_results_grid_measures_cells_by_display_width`.
- Row reads over idle frames, a scroll and a page across 10,000 rows:
  `crates/vix-data-grid/src/view.rs::idle_frames_read_only_the_visible_rows`;
  widening and never shrinking:
  `crates/vix-data-grid/src/view.rs::widths_widen_as_wider_cells_scroll_in_and_never_shrink_while_scrolling`;
  the remembered horizontal offset:
  `crates/vix-data-grid/src/view.rs::the_horizontal_scroll_is_remembered_and_follows_the_cursor`.
- A 10,000-row Table Editor:
  `crates/vix-edit-table/tests/virtual_scroll.rs::ten_thousand_rows_draw_only_the_visible_window`.
- The Criterion bench `crates/vix-edit-table/benches/grid.rs` opens a
  1,000,000-row, 20-column CSV and draws frames idle, after a row down and
  after a page down (`table_editor/open/1000000`,
  `table_editor/frame/{idle,scroll,page}/1000000`), each with a budget in
  `scripts/bench-budgets.json`. It runs by hand, not in the gate.

Untested: the scrollbar's position in a grid's frame is drawn by the shared
`draw_scrollbar` and not asserted per grid.

## Traps

- `vix_edit_table::Grid` has inherent `row_count` and `cell` that count the
  header as row 0; its `GridSource` methods of the same names do not. Call
  `GridSource::row_count(&grid)` when you mean data rows (T1029).
- The results grid's `filtered()` still reads every row when a filter or a
  sort is set; virtual scrolling covers drawing only (T1029).

## Roadmap

T1030 (one key table), T1031 (row selection with a checkbox column), T1032
(mouse selection), T1033 (a right-click menu on the selection), T1034
(resizing and sorting with the mouse), T1035 (more grid views; maintainer
decision), in `tasks.md`, "Run GRID".
