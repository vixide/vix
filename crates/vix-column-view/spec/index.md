# Column View

**Status:** Shipped. The interactive Column View overlay (Org `C-c C-x
C-c`): a live, write-through spreadsheet view onto the outline, driven by
the resolved `vix_org::ColumnsSpec` (`vix_org::resolve_columns_spec`).

Unlike `vix-edit-table`'s detached-grid-then-explicit-save model, column
view edits apply straight through to the real buffer text on every commit:
this matches Emacs's actual semantics (column view is a live overlay on the
*same* buffer, not a scratch copy — other Org commands see an edited
property value immediately) and this codebase's own dominant Org convention
("read whole buffer text → pure transform → splice back"). `ColumnView`
does not own the buffer text; the host (`App` in the root `vix` crate)
passes the active tab's current text into `ColumnView::handle_key` as `&mut
String` and splices any change back via `Tab::editor::set_content`
(persisting to *disk* still goes through the normal save/dirty flow,
unchanged).

## Deliberately unimplemented subset

A pragmatic subset of the Org manual's column-view keys, matching this
codebase's convention elsewhere:

- `SPC` (a transient cell "peek" distinct from `v`) is not modeled; `v`
  alone shows the full value, via `ColumnView::take_status`.
- `C-c C-o` (open the entry in another window) does not apply to a
  single-pane TUI overlay.
- Restricting `e`'s free-text edit to a column's allowed-value list is not
  enforced — `e` can type any value, matching this codebase's general
  "trust the user" convention for other free-text Org fields;
  `Shift+Right`/`p`/digit-select are the constrained-cycle affordances
  instead (Org's `n` is the shared grid key "find next", T1030).

## Contents (`vix_column_view`)

- `ColumnView` — the overlay state: the resolved columns/rows table (from
  `vix_org::build_column_table`), the cell cursor (`row`/`col`), row
  scroll, edit-mode buffer, and per-column display width. `open` resolves
  the spec for the buffer/line and builds the table; `handle_key` is the
  single entry point for input, splicing edits straight into the caller's
  `&mut String` buffer via `vix_org::apply_column_edit`/`set_property`;
  `take_status` drains a one-shot status line (e.g. a `v`-key full-value
  peek).
- Display: `ColumnView` implements `vix_data_grid::GridSource` (a declared
  `%25ITEM` width is fixed, an automatic one is measured by display width
  and held to 3..=40, and `<`/`>` adjust either) and keeps a
  `vix_data_grid::View`, so its horizontal scroll is remembered between
  frames; `draw` draws it, and rebuilding the table bumps `revision`
  ([`vix-data-grid`](../../vix-data-grid/spec/index.md), T1029).
- Grid keys (`grid_keys.rs`, T1030, T1031): the shared key table of
  [`vix-data-grid`](../../vix-data-grid/spec/index.md) is checked after the
  `C-c` chord and before Column View's own keys, so moving, paging, `s`
  sort, `/` filter, `n`/`N` find, `<`/`>` width, `y`/`Y` copy and
  `Space`/`Ctrl+A` selection work as in every grid. `r` rebuilds the table
  from the buffer (it was `g`, now the first row). Sort and filter are a
  view (`Shown`): the buffer's outline order never changes, and an edit
  or a move writes through to the row under the cursor. The checkbox
  column is off unless `set_checkboxes(true)`, which the host calls from
  the `column_view_checkboxes` setting; with it off, `Space` and
  `Ctrl+A` say so in the status line. A rebuild keeps the sort while its
  column exists and drops selected ids past the last row.
- The mouse and the context menu (T1032 to T1034): `ColumnView`
  implements `vix_data_grid::GridControl`. Clicks select rows when the
  checkbox column is on (otherwise they move the cursor), a header click
  sorts and Shift+click or `S` adds a key, and a width set by dragging a
  header border or with `=` is kept in `width_overrides` (no maximum when
  widened by hand). Delete Rows and Duplicate Rows are refused: rows are
  Org headlines.
- `Outcome` — what the host does after a key: `Consumed` (nothing
  further), `Close` (`q`/Esc, or `C-c C-c` off a checkbox-shaped field), or
  `NeedsColumnPrompt` (`Shift+Alt+Right`: the host opens a text prompt for
  a property name, then calls `ColumnView::insert_column_before` with the
  answer). There's no `Save` variant — edits are already live in the
  buffer by the time a key returns.

## Tests

- `crates/vix-column-view/src/tests.rs::every_shared_key_works_in_column_view` (T1030),
  `crates/vix-column-view/src/tests.rs::selection_is_off_by_default_and_says_so`,
  `crates/vix-column-view/src/tests.rs::the_selection_survives_a_sort_a_filter_and_an_edit` (T1031),
  `crates/vix-column-view/src/tests.rs::hand_widths_are_the_width_overrides_and_rows_are_never_deleted` (T1034).

## Roadmap

- Nothing open.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Navigation, scroll, width and property-drawer code uses `get`, iterators and `checked_*`. **Declared (COLUMN-F1):** the automatic column width is held to 3..=40 (a bound of a computed result), an override that would overflow leaves the width unchanged, cursor movement stops at the first and last row and column, and a missing field value shows empty. **Declared (COLUMN-F2):** the revision counter past `u64::MAX` starts again at 0; only its equality with the view's last revision matters.
