# Copy Location

Editor actions `edit.copy_location` and `edit.copy_with_location` (T1084), for
pointing someone, or an assistant, at a place in the code.

- **`edit.copy_location`** copies `path:line`, or `path:start-end` for several
  lines, such as `src/main.rs:3-5`.
- **`edit.copy_with_location`** copies that line and then the selected text in a
  fenced Markdown block tagged with the buffer's language.

## Rules

- The path is relative to the workspace root, with `/` on every platform; a file
  outside the workspace keeps its full path. An untitled buffer uses its tab
  name.
- Lines count from 1. A selection that ends at column 0 does not count that last
  line.
- Without a selection the place is the cursor's line, whole.
- With several carets, each selection is copied in buffer order: locations one
  per line, blocks with a blank line between them.
- The fence is longer than any run of backticks in the text, so the text cannot
  close it.
- What was copied also goes to the clipboard history, and the status line names
  the location. The buffer does not change, so both work in a read-only tab.

## Access

**Edit → Copy Location** and **Edit → Copy with Location**, and the command
palette. No keymap binds them: none has a free key that would read naturally.

## Tests

The rules above are the tests in `tui/src/app/copy_location.rs`.
