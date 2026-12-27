# Table Editor

**Status:** Shipped. The table editor: a spreadsheet-like grid for viewing
and editing delimited data (CSV/TSV) as rows and columns.

Vix's Tools menu offers an *Edit Table* command that parses the active
buffer as CSV or TSV (per the file extension) into a rectangular grid. The
first row is treated as the header. The user navigates a cell cursor with
the arrow keys (or `h`/`j`/`k`/`l`), edits a cell in place, inserts and
deletes rows and columns, sorts by the current column, filters the rows and
finds across cells, and selects rows in a checkbox column. Moving, paging,
sorting, filtering, finding, widening and narrowing, copying and selecting
use the one key table every grid shares
([`vix-data-grid`](../../vix-data-grid/spec/index.md), T1030, T1031). Saving
serializes the grid back to delimited text, in the order shown: a sort is
saved, a filter only hides rows.

This crate is self-contained and host-agnostic: it owns the grid data, the
cursor, the edit and filter buffers, the sort, the row selection, and an undo/redo history, and it interprets
key events itself (returning an `Outcome` telling the host when to close or
save). The host (`App` in the root `vix` crate) only renders the grid,
syncs the visible scroll window, and acts on the returned outcome.

## Contents (`vix_edit_table`)

- `Grid` — the table state: `rows` (the first is the header), the cell
  `row`/`col` cursor (over the rows shown), the current `Mode`
  (`Normal`/`Edit`/`Filter`), edit and filter buffers, a stable id per
  row and the order shown (sort and filter as a view over the stored rows),
  dirty flag, and undo/redo history (capped at 200 steps; a snapshot keeps
  the row ids, so an undo keeps the selection). Inserting a row clears the
  filter so the new row shows; inserting or deleting a column clears the
  sort; deleting a row drops it from the selection.
  `from_text(text, tsv)` parses a buffer in and `to_text()` serializes back
  out in the same dialect (see "The file's dialect"); `handle_key` is the
  single entry point for input.
- Display: `Grid` implements `vix_data_grid::GridSource` (its first row is
  the header, editable in place) and keeps a `vix_data_grid::View`;
  `draw` draws it, reading only the rows on screen, and `revision` changes
  on every edit, undo, redo, sort and structural change, so the view
  measures the columns again ([`vix-data-grid`](../../vix-data-grid/spec/index.md),
  T1029). `row_scroll` still counts the header as row 0.
- Grid keys (`grid_keys.rs`): the shared table first, then the editor's
  own keys (Enter/F2 edit, Delete clears a cell, Alt+arrows insert and
  delete, `u`/Ctrl+R undo and redo, Esc/`q` close). `Space` on the header
  row toggles every shown row. The checkbox column is always on.
  `selection_count`, `toggle_row`, `toggle_all_rows` and `check_hit` serve
  the host's status line and clicks; `take_copy` and `take_status` hand it
  a copy's text and a status-line note.
- The mouse and the context menu (`control.rs`, T1032 to T1034): `Grid`
  implements `vix_data_grid::GridControl`, so a click, a drag, Shift and
  Ctrl clicks select rows, a header click sorts (Shift+click or `S` adds a
  further key; the table keeps a list of keys and saves rows in the order
  shown), and a header border resizes. `delete_picked_rows` and
  `duplicate_picked_rows` act on the selected rows (or the cursor's row),
  each as one undo step, for the menu's Delete Rows and Duplicate Rows.
- `Outcome` — what the host does after a key: `Consumed` (nothing further),
  `Close` (Esc/`q` in normal mode), or `Save` (Ctrl+S — the host persists
  the buffer).

## The file's dialect (T1120)

The table editor saves what it opened (`dialect.rs`): for an unchanged grid
`to_text()` is the input, character for character.

- **Delimiter.** A `.tsv` file is tab-separated with no quoting. Any other
  file uses `,`, `;`, tab or `|`: the one in the first row that the most of
  the first 32 rows use as often (then the more often there), outside quotes;
  a comma when the first row has none.
- **Byte order mark, line breaks, final newline.** A leading BOM is not part
  of the first cell and is written back. Each row keeps its own break (LF or
  CRLF; a lone CR only in a file with no LF); a new row gets the file's first
  one. The last row ends with a break only if the file did.
- **Quoting.** A field not edited is written with the characters it had,
  needless quotes included. An edited or new cell is quoted when it must be,
  when it was, or when every field of the file was quoted.
- **Short rows.** The empty cells that pad a short row are not written unless
  typed in, or in an inserted column.
- **No formula guard.** A cell starting with `=`, `+`, `-` or `@` is written
  as typed. The guard belongs to the conversion tools
  (`vix-convert-tabular`'s `write_csv`/`write_tsv`), which make new files.

In the App, a save from the table editor writes that text exactly: no
trailing-whitespace trim, added final newline or formatter, until the buffer
is edited again. An unchanged grid does not mark its buffer unsaved, and a
read-only buffer is neither changed nor saved.

## Tests

- `crates/vix-edit-table/tests/dialect.rs::an_unchanged_grid_is_written_back_byte_for_byte`,
  `crates/vix-edit-table/tests/dialect.rs::open_and_save_is_the_identity` (property test over
  generated files of each dialect),
  `crates/vix-edit-table/tests/dialect.rs::an_edit_changes_only_its_cell`,
  `tui/tests/integration/text_fidelity.rs::a_read_only_tab_is_left_as_it_is` (T1120).
- `crates/vix-edit-table/src/tests.rs::every_shared_key_works_in_the_table_editor` (T1030),
  `crates/vix-edit-table/src/tests.rs::the_selection_follows_its_rows_through_sort_filter_insert_and_delete`
  (T1031), `crates/vix-edit-table/src/tests.rs::delete_and_duplicate_act_on_the_selection_as_one_undo_step_each`,
  `crates/vix-edit-table/src/tests.rs::header_clicks_sort_by_several_keys_numbered_in_the_header` (T1033, T1034),
  `crates/vix-edit-table/tests/r4.rs::sort_cycles_ascending_descending_off_and_keeps_the_header`,
  `crates/vix-edit-table/tests/r4.rs::the_filter_is_case_insensitive_and_n_wraps`.

## Roadmap

- Nothing open.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Cursor, scroll and search arithmetic uses `checked_*` through small helpers. **Declared (TABLE-F1):** cursor movement and paging stop at the first and last row and column, the last index of an empty list is 0, and the body scroll is kept between row 1 and the last full window; a find that cannot compute its start cell does nothing. **Declared (TABLE-F2):** the revision counter past `u64::MAX` starts again at 0; only its equality with the view's last revision matters.
