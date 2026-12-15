# Data grid (vix-data-grid)

**Status:** Shipped (T1028, T1029, T1030, T1031). One row-and-column grid
view for Vix's tables: display-width cell fitting, remembered scroll offsets,
sampled column widths and virtual scrolling, drawn over a small trait each
grid implements; one key table, one sort rule, and a row selection with a
checkbox column, shared by every grid.

It is shared by Vix's three grids: the Table Editor (`vix-edit-table`, Edit → Mode → Edit
Table), Org Column View (`vix-column-view`, `org.column_view`) and the
database results grid (`vix-db`, the workbench's results pane). Each grid
implements the small `GridSource` trait; a `View` kept beside it owns the
column widths, the scroll offsets, the visible rows and columns, and drawing
the header, cells, cursor or row selection, sort marker and edit buffer. The
crate has no action ids or menu items of its own: its keys are a table each
grid reads while it has focus (below), not actions, so they are in no menu
or palette; the generated keybinding reference and every cheat sheet list
them under "Grid keys".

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
| `checkboxes` | whether the checkbox column is drawn (T1031) |
| `row_id(row)` | the stable id of shown row `row`, which a sort or a filter does not change (T1031) |

The last seven have defaults (no cursor, no edit, no sort, a 3 to 24 band,
the host's styles, no checkbox column, the row's position as its id).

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

## Keys (T1030)

One table, `vix_data_grid::KEYS`, used by all three grids; `command(key)`
looks a key up and `moved` moves a cursor the same way in each. A grid
checks it before its own keys. Letters ignore Shift except where the
uppercase letter is its own key (`G`, `N`, `Y`).

| Keys | Command | Does |
| --- | --- | --- |
| `Up`, `k` | `Up` | one row up |
| `Down`, `j` | `Down` | one row down |
| `Left`, `h` | `Left` | one column left |
| `Right`, `l` | `Right` | one column right |
| `PageUp` | `PageUp` | a page of rows up |
| `PageDown` | `PageDown` | a page of rows down |
| `g`, `Ctrl+Home` | `FirstRow` | the first row |
| `G`, `Ctrl+End` | `LastRow` | the last row |
| `Home` | `FirstColumn` | the first column |
| `End` | `LastColumn` | the last column |
| `s` | `Sort` | cycle the sort on the cursor's column (below) |
| `/` | `Filter` | type a filter; each keystroke filters again, Enter keeps it, Esc clears it |
| `n` | `FindNext` | the next shown cell containing the filter text, wrapping |
| `N` | `FindPrevious` | the previous one, wrapping |
| `>` | `Widen` | widen the cursor's column by one, within its band |
| `<` | `Narrow` | narrow it by one, within its band |
| `y` | `CopyCell` | copy the cursor's cell |
| `Y` | `CopyRows` | copy the selected rows, hidden ones too, as tab-separated text; with none selected, the cursor's row |
| `Space` | `ToggleRow` | select or clear the cursor's row (T1031) |
| `Ctrl+A` | `ToggleAll` | select every shown row, or clear them when all are (T1031) |

A key a grid cannot honor says so in the status line instead of doing
nothing (`vix_data_grid::refused`): `n`/`N` with no filter typed
(`status.grid_no_query`), `Space`/`Ctrl+A` in a grid without the checkbox
column (`status.grid_no_selection`, naming the setting that turns it on),
a copy with nothing under the cursor (`status.grid_nothing_to_copy`), and a
search that finds nothing (`status.grid_not_found`). Editing a read-only
result set keeps its own message (`vix-db`). A copy reports
`status.grid_copied_cell` or `status.grid_copied_rows`; the host puts the
text on the clipboard (`take_copy`).

Where a grid had its own meaning for a key, the shared table wins:

- Column View: `n` (cycle to the next allowed value) is `Shift+Right` or
  `p` backwards (`Shift+Left` forward and back as before), and `g`
  (rebuild) is `r`.
- Results grid: `Home`/`End` move to the first and last column (`g`/`G` are
  the rows), and `Ctrl+A` selects rows (`a` still opens Ask AI).
- Table Editor: `Space` on the header row toggles every shown row, as the
  header's box does.

## Sorting (T1030)

One comparison, `compare_cells`: cells that parse as finite numbers sort
as numbers and before text; text sorts case-insensitively, then exactly;
empty cells (only spaces) sort last whichever the direction. One rule,
`cycle_sort`: `s` on a column sorts it ascending, again descending, again
off; `s` on another column starts that one ascending. `sort_rows` is
stable, so equal rows keep their order.

Sort and filter are views in all three grids: the rows keep their stored
order, and `visible_rows` gives the order shown. The Table Editor saves the
rows in the order shown (a sort marks the table changed); a filter hides
rows but saving keeps them. Column View's sort and filter never touch the
Org buffer; the results grid's export writes the order shown.

## Selection and the checkbox column (T1031)

`Selection` is a set of row ids (`RowId`, from `GridSource::row_id`),
kept by the `View` apart from the cell cursor, so moving never changes it,
and a sort or a filter keeps it. A row a filter hides stays selected and is
counted apart: `Selection::count(visible)` gives a `SelectionCount` of
selected-and-shown, shown, and hidden-but-selected rows, and `selected`
words it for the status line: "N of M selected", plus "K more hidden by the
filter" when K is not 0 (empty when nothing is selected).

Ids: the Table Editor gives each row an id when it is read or inserted, and
drops it when the row is deleted; the results grid uses a row's place in the
result as it arrived, and a new result clears the selection
(`Browser::set_results`); Column View uses a row's place in the table, and
a rebuild drops ids past the last row.

When `GridSource::checkboxes` is true the first column is a checkbox: each
row draws `[ ]` or `[x]`, and the header draws the state of the shown
rows, `HeaderCheck::Empty` `[ ]`, `Checked` `[x]` when every shown row is
selected, or `Partial` `[-]` when some are. `View::set_check_glyphs` picks
the glyphs: `CheckGlyphs::Brackets` (the default) or `CheckGlyphs::Ballot`
(`☐`, `☑`, `⊟`) for a font that has them. `View::check_hit(x, y)` names
what the last frame drew at a point (`CheckHit::Header` or
`CheckHit::Row(n)`), so a click on a row's box toggles it and a click on
the header's box toggles every shown row, as `Space` and `Ctrl+A` do.

| Grid | Checkbox column |
| --- | --- |
| Table Editor | on |
| Results grid | on |
| Column View | off; the `column_view_checkboxes` setting turns it on |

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
- `crates/vix-data-grid/src/view.rs::View` (`render`, `follow_row`,
  `adjust_width`, `check_hit`)
- `crates/vix-data-grid/src/keys.rs::KEYS`, `command`, `moved` (T1030)
- `crates/vix-data-grid/src/rows.rs::compare_cells`, `cycle_sort`,
  `sort_rows`, `visible_rows`, `find`, `tsv` (T1030)
- `crates/vix-data-grid/src/selection.rs::Selection`, `HeaderCheck`,
  `SelectionCount` (T1031)
- `crates/vix-data-grid/src/notes.rs`: the status-line words (T1030, T1031)
- `crates/vix-edit-table/src/grid_keys.rs`, `crates/vix-column-view/src/grid_keys.rs`,
  `crates/vix-db/src/results/keys.rs`: each grid's use of the table
- `tui/src/app/data_grid.rs`: clipboard, status and checkbox clicks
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
  `crates/vix-data-grid/src/view/tests.rs::idle_frames_read_only_the_visible_rows`;
  widening and never shrinking:
  `crates/vix-data-grid/src/view/tests.rs::widths_widen_as_wider_cells_scroll_in_and_never_shrink_while_scrolling`;
  the remembered horizontal offset:
  `crates/vix-data-grid/src/view/tests.rs::the_horizontal_scroll_is_remembered_and_follows_the_cursor`.
- A 10,000-row Table Editor:
  `crates/vix-edit-table/tests/virtual_scroll.rs::ten_thousand_rows_draw_only_the_visible_window`.
- The Criterion bench `crates/vix-edit-table/benches/grid.rs` opens a
  1,000,000-row, 20-column CSV and draws frames idle, after a row down and
  after a page down (`table_editor/open/1000000`,
  `table_editor/frame/{idle,scroll,page}/1000000`), each with a budget in
  `scripts/bench-budgets.json`. It runs by hand, not in the gate.

- The key table, the moves and the sort cycle:
  `crates/vix-data-grid/src/keys.rs` and `crates/vix-data-grid/src/rows.rs` tests
  (numbers before text, empty last in both directions, stable).
- Each key in each grid (T1030):
  `crates/vix-edit-table/src/tests.rs::every_shared_key_works_in_the_table_editor`,
  `crates/vix-column-view/src/tests.rs::every_shared_key_works_in_column_view`,
  `crates/vix-db/src/results/keys.rs::every_shared_key_works_in_the_results_grid`.
- The selection set across sort, filter, insert and delete (T1031):
  `crates/vix-data-grid/src/selection.rs` tests,
  `crates/vix-edit-table/src/tests.rs::the_selection_follows_its_rows_through_sort_filter_insert_and_delete`,
  `crates/vix-column-view/src/tests.rs::the_selection_survives_a_sort_a_filter_and_an_edit`,
  `crates/vix-db/src/results/keys.rs::the_selection_survives_sort_and_filter_and_a_new_result_clears_it`.
- The three header states and the click targets:
  `crates/vix-data-grid/src/view/tests.rs::the_checkbox_column_draws_the_three_header_states`,
  `crates/vix-data-grid/src/view/tests.rs::a_click_on_the_checkbox_column_names_the_header_or_a_row`,
  `tui/src/app/data_grid.rs::clicking_the_table_editor_boxes_selects_and_the_status_line_counts`;
  Column View's setting:
  `tui/src/app/org_table/tests.rs::column_view_draws_boxes_only_when_its_setting_is_on`.

Untested: the scrollbar's position in a grid's frame is drawn by the shared
`draw_scrollbar` and not asserted per grid.

## Traps

- `vix-data-grid` is published (3.2.0): its public API grows only
  additively (T1031). New `GridSource` methods get default bodies, new public
  structs and enums are `#[non_exhaustive]`, and `Look` (all fields
  public) gets no new fields; per-view choices such as the check glyphs are
  `View` methods instead.

- `vix_edit_table::Grid` has inherent `row_count` and `cell` that count the
  header as row 0; its `GridSource` methods of the same names do not. Call
  `GridSource::row_count(&grid)` when you mean data rows (T1029).
- A selection is kept by row id: a grid whose rows can move (a sort, an
  insert, a delete) must give each row an id that moves with it, never its
  shown position (T1031).
- The results grid's `filtered()` still reads every row when a filter or a
  sort is set; virtual scrolling covers drawing only (T1029).

## Roadmap

T1032
(mouse selection), T1033 (a right-click menu on the selection), T1034
(resizing and sorting with the mouse), T1035 (more grid views; maintainer
decision), in `tasks.md`, "Run GRID".
