# Edit Table

Edit Table opens the active buffer as a spreadsheet-like grid of rows and columns,
so you can view and edit delimited data — **CSV** and **TSV** — without counting
commas. It is one of Vix™'s *edit surfaces*: a full-screen overlay over the editor
that owns its own keys and saves back to the buffer.

## Opening

Open it from **Edit → Mode → Table…** or the command palette (*Edit Table*). The
delimiter is chosen from the file: a `.tsv` file is tab-separated, and any other
is read with RFC 4180 quoting and the delimiter its first rows use (`,`, `;`,
tab or `|`). The first row is treated as the header and is pinned while you
scroll.

## Moving around

- **Arrow keys** or **h / j / k / l** move the cell cursor.
- **PageUp / PageDown** move by a screen; **Home / End** jump to the first / last
  column; **g / G** (or **Ctrl + Home / End**) jump to the first / last row.
- **> / <** widen and narrow the current column.

These keys, sorting, filtering, finding, copying and selecting below are the
same in the Org Column View and the database results grid; the full table is
under "Grid keys" in the [shared keybinding reference](../reference/keybindings-shared.md).

## Editing

- **Enter** or **F2** edits the selected cell; type to change it, then **Enter**
  commits and moves down, **Tab** commits and moves right, **Esc** cancels.
- **Delete** clears the current cell.
- **Alt + ↑ / ↓** insert a row above / below; **Alt + ← / →** insert a column to
  the left / right. **Alt + Delete** deletes the row; **Alt + Backspace** deletes
  the column. At least one row and one column always remain.
- **s** sorts the data rows by the current column: press it again for
  descending, a third time to turn the sort off (numbers sort as numbers and
  before text, empty cells last; the header stays put). Saving writes the rows
  in the order shown.
- **/** filters the rows as you type: only rows with a cell containing the
  text stay shown; **Enter** keeps the filter, **Esc** clears it. **n / N**
  move to the next / previous cell containing it. A filter only hides rows;
  saving keeps them.

## Selecting and copying

- The first column is a checkbox. **Space** (or a click on a row's box)
  selects or clears the row; **Ctrl + A** (or a click on the header's box)
  selects every shown row, and again clears them. The header's box shows
  `[ ]`, `[x]` or `[-]` when only some are selected, and the status line
  says "N of M selected", counting rows a filter hides apart.
- **y** copies the current cell; **Y** copies the selected rows (or the
  current row) as tab-separated text.
- **u** undoes, **Ctrl + R** redoes.

## Saving and closing

**Ctrl + S** serializes the grid back to delimited text in the active buffer and
saves it (the normal Save / Save As flow applies). **Esc** or **q** closes the
editor. A `*` in the title marks unsaved edits.

The file is saved the way it was opened: the same delimiter, byte order mark,
line endings, final newline and quoting. Only the cells you changed are written
differently, so saving an unchanged table changes no byte. Such a save is not
trimmed or formatted, and a cell beginning with `=`, `+`, `-` or `@` is
written as typed. A read-only buffer is not saved.

## Large tables and wide characters

The grid reads only the rows on screen, so a table of 100,000 rows scrolls
as fast as a small one; a column widens when a wider cell scrolls into view
and does not narrow again while you scroll. Cells are measured in terminal
columns: Chinese, Japanese and Korean text and most emoji take two columns,
so the columns after them stay aligned, and a cell too wide for its column
ends in `…`. The Org Column View and the database results grid share this
grid; see the [data grid specification](../../crates/vix-data-grid/spec/index.md).

See also the [Edit Outline](../edit-outline/index.md) prose outliner and the
specification at `crates/vix-editor/spec/edit-table/index.md`.

---

Vix™ and Vix IDE™ are trademarks.
