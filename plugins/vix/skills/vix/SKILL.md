---
name: vix
description: Use Vix's read-only MCP tools to see a workspace as the Vix editor sees it, such as the files the user last had open, a file's symbols or outline, unresolved merge conflicts, SQLite schemas, and database connections the user shared. Use them before guessing at structure or querying a database another way.
---

# Vix: read the workspace as the editor sees it

The `vix` MCP server (`vix --mcp`) answers questions about the project
folder it was started in. Every tool is read-only: none writes a file, a
setting or a database. Paths are relative to the workspace root and must stay
inside it; secret files (`.env`, private keys, `credentials*`, anything under
`.git/` or `.ssh/`) and files over 2 MiB are refused.

## When to use which tool

| You want | Tool |
| --- | --- |
| What the user was working on: the files Vix last had open here | `list_open_buffers` |
| A file's saved text (not unsaved edits in a running Vix) | `read_buffer` |
| The declarations in a file, with line numbers, without a language server | `document_symbols` |
| The shape of a long Markdown or Org document, or a code file | `outline` |
| Unresolved merge-conflict blocks in one file or in every open buffer | `diagnostics` |
| Tables, views and columns of the SQLite files in the workspace | `db_schema` |
| The database connections the user chose to share with agents | `db_connections` |
| The tables, views and routines of one schema on a shared connection | `db_tables` |
| One table's columns, keys, indexes and constraints | `db_describe` |
| A read-only `SELECT`, `WITH`, `EXPLAIN`, `SHOW` or `VALUES` statement | `db_query` |

## Good habits

- Start with `list_open_buffers` when the user says "this file" or "what I
  was doing": those are the files their last Vix session had open.
- Use `outline` or `document_symbols` to find the part of a large file you
  need before reading all of it.
- `diagnostics` reports merge conflicts only; it says
  `"language_server": "not_running"` because no language server runs in
  this mode. Run the project's own build or linter for compiler errors.
- For databases, call `db_schema` (SQLite files) or `db_connections` first,
  then `db_tables` and `db_describe`, and only then `db_query`. A
  connection the user did not share does not exist for you; ask the user to
  turn on **Share with MCP** for it in Vix's DB workbench rather than
  looking for credentials.
- `db_query` returns at most 100 rows as text and runs in a read-only
  transaction that is rolled back. Every database tool call is logged on the
  user's machine.
- When a tool refuses a path, do not try another way around the refusal: the
  file is outside the workspace or may hold secrets.
