# Data grid (vix-data-grid)

**Status:** Shipped (T1028, T1029, T1030, T1031, T1032, T1033, T1034, T1051, T1052, T1180). One row-and-column grid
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
| `Shift+Up`, `Shift+Down` | `ExtendUp`, `ExtendDown` | move one row and select from the anchor to the new row (T1032) |
| `Shift+PageUp`, `Shift+PageDown` | `ExtendPageUp`, `ExtendPageDown` | the same a page at a time (T1032) |
| `S` | `AddSort` | add the cursor's column as a further sort key, or cycle it (T1034) |
| `=` | `FitColumn` | fit the cursor's column to its widest sampled cell (T1034) |
| `Menu`, `Shift+F10` | `ContextMenu` | open the grid's context menu at the cursor's row (T1033) |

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

## Selection summary (T1180)

While rows are selected, each grid shows a summary of their cells in the
cursor's column, rows a filter hides included (the rows Copy and Export act
on): the sum, average, minimum and maximum of the cells that are numbers,
then the counts. The Table Editor and Column View show it in their status
line, after "N of M selected" and before the key hint (after a filter or
edit being typed); the results grid shows it in the pane's bottom border.
With no row selected there is none.

| Part | Meaning |
| --- | --- |
| `sum`, `avg`, `min`, `max` | of the numbers; left out when there are none |
| `count` | cells that are not empty |
| `numbers` | shown when only some of those are numbers |
| `empty` | cells that are empty or only spaces (a database `NULL` is one), shown when not 0 |

- A cell is a number exactly when the sort takes it as one: trimmed, it
  parses as a finite number with a `.` decimal point and no digit grouping.
- Integers and plain decimals are added and compared exactly (`0.1` and
  `0.2` make `0.3`; a `bigint` keeps its last digit). An average that needs
  more than six further places is rounded and marked `≈`, as is any value
  worked in floating point (an exponent, or more digits than 128 bits hold).
  A sum past that range reads "sum too large"; the average still shows.
- Minimum and maximum are shown as their cells have them (rounded past 32
  characters).
- `View::selection_summary(revision, col, read)` returns a `Summary`;
  `read` adds the selected cells to a `Tally`. The result is kept per column
  until the grid's revision or the selection changes, so a frame reads no
  cell for it however many rows are selected. A `Selection` carries a stamp,
  renewed only when its rows change, so that comparing takes no walk of it.
  The results grid's revision for this covers staged values
  (`vix-db`'s `Browser::selection_summary`).

## The mouse (T1032)

`Pointer` turns mouse events into grid changes for any grid behind the
`GridControl` trait (`control.rs`); the host keeps one and passes it each
event with the time (`Pointer::on_mouse`), and calls `Pointer::tick` on
its timer while `dragging()`. `View::row_at`, `header_at` and
`row_position` read the last frame's geometry.

- A click on a row selects that row only, moves the cursor there and sets
  the anchor. A drag selects from the anchor to the row under the pointer;
  held above or below the grid, each tick moves one more row and scrolls,
  as the editor's drag does (T581).
- `Shift+click` selects from the anchor to the row clicked.
- `Ctrl+click` (`Cmd+click` on macOS, which the GUIs report as Super)
  adds or removes one row and keeps the rest.
- `Shift+Up`/`Shift+Down` and `Shift+PageUp`/`Shift+PageDown` extend
  from the anchor the same way from the keyboard.
- A click on a box in the checkbox column toggles it (T1031); the header's
  box toggles every shown row.
- A grid without the checkbox column (Column View with
  `column_view_checkboxes` off) still moves the cursor on a click and
  says that selection is off on `Ctrl+click`.

Terminals that keep a modified click for themselves, and the keys to use
there:

| Terminal | What it does with the click | Use instead |
| --- | --- | --- |
| Most terminals (xterm, GNOME Terminal, Konsole, Windows Terminal, Alacritty, kitty, WezTerm) | `Shift+click` and `Shift+drag` select text in the terminal and never reach Vix | `Shift+Up`/`Shift+Down`, `Shift+PageUp`/`Shift+PageDown` |
| macOS Terminal.app | `Ctrl+click` is a right click | `Space` toggles the cursor's row |
| iTerm2 | `Cmd+click` opens links; `Ctrl+click` can be a right click | `Space` |
| tmux, screen | pass the modifiers through only with mouse mode on and an up-to-date terminal | the keys above |
| Linux console (no mouse protocol) | no mouse | the keys above |

The GUIs report every modifier.

## The context menu (T1033)

A right click on a row, the `Menu` key, `Shift+F10` or the
`grid.context_menu` action opens the grid's context menu: a right click
on a selected row keeps the selection, on an unselected row it selects
only that row; the keys open it at the cursor's row. The menu takes its
items from the surface, `MENU` (a `None` is a separator). Each item is a
`GridAction` with an action id and a `run_action` arm in the App
(`tui/src/app/grid_host.rs::run_grid_action`); `vix_data_grid::run`
performs it on any `GridControl`.

| Item | Action id | Applies to |
| --- | --- | --- |
| Copy | `grid.copy_tsv` | every grid: tab-separated, header first |
| Copy as CSV | `grid.copy_csv` | every grid (RFC 4180, `csv`) |
| Copy as JSON | `grid.copy_json` | every grid: an array of objects keyed by header, values as strings (`json`) |
| Copy as SQL INSERT | `grid.copy_sql_insert` | the results grid: one `INSERT` per row in the connection's dialect; empty cells are `NULL` |
| Delete Rows | `grid.delete_rows` | the Table Editor, one undo step; the results grid stages the deletes for `W` |
| Duplicate Rows | `grid.duplicate_rows` | the Table Editor, each copy after its row, one undo step |
| Export Selected Rows | `grid.export_rows` | every grid: the header and rows to a file the App asks for (below, T1052) |
| Export Selected Rows to New Tab | `grid.export_rows_tab` | every grid: the header and rows as CSV in a new untitled tab (what Export Selected Rows did before T1052) |
| Select All / Clear Selection | `grid.select_all`, `grid.clear_selection` | grids with the checkbox column |

The rows an item acts on are the selected rows in the order shown, hidden
ones too, or the cursor's row with none selected (`GridControl::action_rows`).
An item that cannot apply is drawn dimmed with its reason
(`vix_data_grid::refusal`, `ui.grid_reason_*`) and says the reason in the
status line when chosen; it runs nothing.

## Exporting rows to a file (T1052)

`grid.export_rows` takes the action rows and the header when chosen, then
asks for a path (`PromptKind::GridExport`) seeded with `<stem>-rows.csv`
in the project folder: the stem is the file the Table Editor or Column
View shows, or the table the results grid previews
(`vix_db::Browser::results_table`), else `table`, `columns` or
`results`; a character other than a letter, digit, `-`, `_` or `.`
becomes `_`, and a taken name is numbered (`-rows-2.csv`, up to 99).

- A name ending in `.tsv` (any case) writes TSV (`tsv_file`: a tab or
  line break inside a cell becomes one space, as TSV has no quoting);
  any other name writes CSV (`csv`, RFC 4180 quoting). The header row is
  always first, the rows in the order shown.
- The write goes through the workspace authority's crash-safe
  `write_atomic`, so a remote workspace writes on its host.
- A path under a `read_only_paths` pattern, a read-only file, or one in
  a folder that cannot be written is refused before anything is asked or
  written (`msg.replace_read_only_skipped`, in Messages and the status
  line).
- An existing file (or a symbolic link) is not replaced without a yes:
  the Save As question (`confirm.save_as_overwrite`, `y` or `n`/Esc;
  `ConfirmKind::GridExportOverwrite`); `n`, Esc or an empty path write
  nothing (`status.grid_export_cancelled`).
- The result goes to Messages (`msg.grid_exported_file`, or
  `msg.grid_export_failed` as an error) and the status line.
- Esc at the prompt cancels. The old behavior, the CSV in a new untitled
  tab, is the separate action `grid.export_rows_tab` (Export Selected Rows
  to New Tab), in the context menu and the palette.
- The prompt and the question are drawn and take keys over the grids
  (the `GridQuestion` overlay row, above the Table Editor, Column View,
  the workbench and the context menu; `spec/overlay-priority`).

## Resizing and sorting with the mouse (T1034)

- Dragging the gap right of a header cell resizes the column: at least
  `MIN_HAND_WIDTH` (3), with no maximum. A width set this way is a hand
  width (`View::set_width`) that `<`/`>` move further.
- A double click on that gap (two presses within `DOUBLE_CLICK`), or `=`,
  fits the column to its widest cell over the T1029 sample
  (`View::fit_width`).
- A click on a header cell cycles the sort as `s` does (▲/▼).
  `Shift+click` or `S` adds the column as a further key (ascending, then
  descending, then removed, `add_sort_key`); with several keys each header
  marker is numbered by priority (`▲1`, `▼2`). `sort_rows_by` and
  `visible_rows_by` sort by the keys in order, each with
  `compare_cells`. A plain click or `s` goes back to one key.
- The results grid sorts by several keys the same way (T1051), with the
  same keys, clicks and numbered markers. `vix-db`'s published
  `Grid::sort` holds one key, so it stays the first key, for callers that
  read or set it, and the workbench keeps the whole list beside it:
  `Browser::sort_results(col, add)` is `s`/a click (`add` false) or
  `S`/Shift+click (`add` true), `Browser::results_sort_keys` gives the
  keys and `Browser::shown_rows` the rows in the order shown
  (`Grid::filtered_by(keys)`). Code that sets `Grid::sort` itself is
  still obeyed: when the field no longer names the first kept key, the
  grid sorts by the field alone. Empty cells (SQL `NULL`) sort last under
  every key, and numbers compare as numbers, as with one key.
- Hand widths survive closing and reopening the same file (Table Editor,
  Column View) or rerunning the same query (results grid) in the session:
  the App keeps them per `table:`/`columns:` path or `query:` statement and
  saves them beside the session (`vix_session::GRID_WIDTHS_KEY`). In
  Column View they are its `width_overrides`.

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
  `crates/vix-db/src/results/keys.rs`: each grid's use of the table;
  `crates/vix-db/src/results/sort.rs`: the results grid's sort keys (T1051)
- `crates/vix-data-grid/src/pointer.rs::Pointer`, `crates/vix-data-grid/src/view/hits.rs` (T1032, T1034)
- `crates/vix-data-grid/src/control.rs::GridControl`, `GridAction`, `MENU`, `run`, `refusal`; `crates/vix-data-grid/src/export.rs::csv`, `json` (T1033)
- `crates/vix-edit-table/src/control.rs`, `crates/vix-column-view/src/grid_source.rs`, `crates/vix-db/src/results/control.rs`: each grid's `GridControl`
- `tui/src/app/grid_export.rs` and `tui/src/app/overwrite.rs`: export to
  a file and its overwrite question (T1052);
  `crates/vix-data-grid/src/export.rs::tsv_file`
- `tui/src/app/data_grid.rs`: clipboard and status; `tui/src/app/grid_host.rs`: mouse routing, the grid menu, the `grid.*` actions and kept widths; `tui/src/app/context_menu.rs`: the menu's rows
- `crates/vix-session/src/grid_widths.rs`: the saved widths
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
  `tui/src/ui/edit_surfaces/tests.rs::table_editor_measures_cells_by_display_width`,
  `tui/src/ui/edit_surfaces/tests.rs::column_view_measures_cells_by_display_width`,
  `tui/src/ui/db/tests.rs::the_results_grid_measures_cells_by_display_width`.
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
- The selection summary (T1180): what counts, exactness, its words and that
  it reads again only after a change, `crates/vix-data-grid/src/summary/tests.rs`;
  the Table Editor after an edit and an undo,
  `crates/vix-edit-table/src/tests.rs::the_selection_summary_follows_edits_undo_and_the_cursor_column`;
  the results grid with staged values,
  `crates/vix-db/src/results/summary.rs` tests; drawn by all three grids,
  `tui/src/ui/edit_surfaces/data_grid/summary_tests.rs`.
- The selection set across sort, filter, insert and delete (T1031):
  `crates/vix-data-grid/src/selection.rs` tests,
  `crates/vix-edit-table/src/tests.rs::the_selection_follows_its_rows_through_sort_filter_insert_and_delete`,
  `crates/vix-column-view/src/tests.rs::the_selection_survives_a_sort_a_filter_and_an_edit`,
  `crates/vix-db/src/results/keys.rs::the_selection_survives_sort_and_filter_and_a_new_result_clears_it`.
- The three header states and the click targets:
  `crates/vix-data-grid/src/view/tests.rs::the_checkbox_column_draws_the_three_header_states`,
  `crates/vix-data-grid/src/view/tests.rs::a_click_on_the_checkbox_column_names_the_header_or_a_row`,
  `crates/vix-data-grid/src/pointer/tests.rs::a_click_on_a_box_toggles_it_and_the_header_box_toggles_all`;
  Column View's setting:
  `tui/src/app/org_table/tests.rs::column_view_draws_boxes_only_when_its_setting_is_on`.
- Mouse selection with synthetic events (T1032):
  `crates/vix-data-grid/src/pointer/tests.rs::a_click_selects_one_row_and_a_drag_extends_scrolling_past_the_edge`,
  `crates/vix-data-grid/src/pointer/tests.rs::shift_extends_from_the_anchor_and_ctrl_toggles_one_row`,
  `crates/vix-data-grid/src/keys.rs::extending_moves_move_like_their_plain_keys`,
  in the App `tui/src/app/grid_host/tests.rs::clicks_drags_shift_and_ctrl_select_rows_in_the_table_editor`,
  and in a GUI `gui/vix-bui/src/model.rs::grid_rows_select_with_clicks_shift_clicks_and_open_the_menu`.
- The context menu (T1033): both open paths and disabled items,
  `tui/src/app/grid_host/tests.rs::the_context_menu_opens_by_right_click_and_by_key_with_the_grid_items`;
  each item, `tui/src/app/grid_host/tests.rs::every_grid_item_is_an_action_with_one_undo_step_in_the_table_editor`,
  `crates/vix-data-grid/src/pointer/tests.rs::a_right_click_keeps_a_selected_row_and_selects_an_unselected_one`,
  `crates/vix-edit-table/src/tests.rs::delete_and_duplicate_act_on_the_selection_as_one_undo_step_each`,
  `crates/vix-db/src/results/control.rs::copies_as_inserts_sorts_by_several_keys_and_refuses_a_read_only_delete`,
  `crates/vix-data-grid/src/export.rs` tests.
- Export to a file (T1052): CSV and TSV content and quoting, the seeded
  and numbered name, the overwrite question and Messages, from each grid,
  `tui/src/app/grid_export/tests.rs` (`the_table_editor_exports_csv_and_tsv_to_the_seeded_name`,
  `an_existing_file_is_replaced_only_after_a_yes`,
  `read_only_paths_and_read_only_folders_are_refused`,
  `column_view_exports_its_rows_named_after_the_org_file`,
  `the_results_grid_exports_its_rows_named_results`),
  `crates/vix-data-grid/src/export.rs::tsv_files_keep_their_columns_and_take_no_quotes`,
  `crates/vix-db/src/results/control.rs::a_previewed_table_names_the_results_and_a_query_does_not`.
- Resizing and sorting (T1034): limits and fit,
  `crates/vix-data-grid/src/pointer/tests.rs::header_clicks_sort_and_borders_resize_and_fit`;
  several keys, `crates/vix-data-grid/src/rows.rs::several_keys_sort_in_order_and_shift_adds_cycles_and_removes`,
  `crates/vix-edit-table/src/tests.rs::header_clicks_sort_by_several_keys_numbered_in_the_header`;
  the results grid (T1051), `crates/vix-db/src/results/sort.rs` tests (two
  keys, the second reversed, NULLs last both ways, a key removed, the
  public field still obeyed) and the numbered header
  `tui/src/ui/db/grid.rs::several_sort_keys_sort_the_rows_and_are_numbered_in_the_header`;
  persistence, `tui/src/app/grid_host/tests.rs::header_clicks_sort_and_widths_set_by_hand_survive_a_reload_and_a_restart`,
  `crates/vix-session/src/grid_widths.rs::grid_widths_round_trip_per_workspace_beside_the_bookmarks`,
  `crates/vix-column-view/src/tests.rs::hand_widths_are_the_width_overrides_and_rows_are_never_deleted`.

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
- `GridSource::sort` is the first key; a grid with several keys also
  overrides `sort_keys`, which the header draws from (T1034).
- The results grid's `Grid::filtered` and `selected_*` know only the first
  key: use `Browser::shown_rows` and `shown_selected_*` (T1051).
- `GridControl` gained no required method after T1033 shipped it: add
  new ones with default bodies.

## Roadmap

T1035 (more grid views; maintainer decision), in `tasks.md`, "Run GRID".
Planned, from [the datarig lessons](../../../spec/lessons/dokadev/datarig/index.md): `NULL` shown apart from empty text
(T1172), additive.
