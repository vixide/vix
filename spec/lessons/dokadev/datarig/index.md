# Lessons from datarig

**Status:** research and advice (2027-01-01). Built the same day: T1160–T1165,
T1170, T1173 and T1180; the rest is not started. The tables below describe Vix
before those changes. The adopted lessons are T1160–T1187 in
[`tasks.md`](../../../../tasks.md#run-rig--lessons-from-datarig-2027-01-01).

*Sources: a clone of [DokaDev/datarig](https://github.com/DokaDev/datarig) at
`a81365eb` (2027-01-01, version 0.68.2), read as data; nothing from it was
built or run. One later commit,
[`e477b77`](https://github.com/DokaDev/datarig/commit/e477b777b9aed4ffe074373fbf50e142068a4363),
was read by its title and file list only. Repository figures are from the
GitHub API on the same day. Vix facts are from this repository at `61e9225f`,
from reading code; no fault was reproduced against a running server. datarig is
dual-licensed MIT or Apache-2.0; this study takes ideas, not code.*

## What it is

datarig is a terminal database client and SQL editor. It calls itself
keyboard-first, light, fast and safe by default, and says it is early, before
1.0 ([readme](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/README.md)).

| Topic | Fact |
| --- | --- |
| Front end | One terminal program on `ratatui`, for macOS, Linux and Windows (running on Windows is untested) |
| Engines | PostgreSQL in full; MySQL, MariaDB, SQLite and SQL Server in part |
| Features | Schema explorer, SQL editor with vim keys, editable grid, query plans, charts, server monitor, SSH tunnels, TLS, poolers |
| Size | about 573,000 lines of Rust under `crates/`, tests included |
| Age | repository created 2026-09-29 |
| Reach | 200 stars, 12 forks |
| License | MIT or Apache-2.0 |

## Assessment

datarig is a dedicated client, and far deeper than an editor's database panel
needs to be: its own SSH, per-engine statement readers, paging with spill
files, a server monitor, many views of a query plan. Vix should not chase that
breadth.

What it does better, and what matters more than any feature, is that it treats
"safe" as a property to enforce: it refuses what it cannot prove is a read,
never ends a transaction the user opened, states why it asks, keeps `NULL`
apart from empty text, and checks a typed value before it is sent. Comparing
against that found faults in Vix's workbench that can change or lose data.

**Advice: fix the faults before taking any feature** (T1160–T1165). Then take
the cheap safety conveniences (T1170, T1173, T1180). Treat the larger additions
(paging, range paste, sessions and blockers) as optional, to be chosen after
using the workbench for real work.

## Faults in Vix that the comparison exposed

Ranked by what can be lost.

| # | Fault | How known | What datarig does | Task |
| --- | --- | --- | --- | --- |
| 1 | Some generated SQL is not quoted for its engine | read | Builds statements per engine and checks typed values ([editing](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/editing.md)) | T1161 |
| 2 | The read-only guard is a list of write words, not of reads; MySQL has no server-side backstop | read | Refuses what is not provably a read, and asks the server to enforce it where it can ([environments](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/environments.md)) | T1160 |
| 3 | Applying grid edits commits a transaction the user opened | read | Runs inside it under a savepoint and commits nothing ([manual-commit](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/manual-commit.md)) | T1164 |
| 4 | A failed query can leave the grid editable for an earlier table | read | Ties editing to the result on screen ([editing](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/editing.md)) | T1163 |
| 5 | SQLite number-like text, and stored text starting with `=`, are not kept as text | read | Keeps a value as the column's type ([editing](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/editing.md)) | T1162 |
| 6 | The transaction state is guessed from the first word, and decides whether a write asks | read | Shows the open transaction and asks before it can be lost ([manual-commit](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/manual-commit.md)) | T1165 |
| 7 | Connections are identified by a name that need not be unique | read | | T1166 |
| 8 | A worker thread's panic restores the terminal under a running editor | read | | T1169 |
| 9 | TLS through a tunnel, `ssh` prompts, SQLite file creation | not confirmed | Verifies the database's host through a tunnel ([tls](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/tls.md)) | T1167 |
| 10 | MCP queries may call server functions that act outside a read-only transaction | not confirmed | | T1168 |

## Lessons

Ranked by value over effort. Sizes: S, M.

| # | datarig does | Vix today | Size | Task |
| --- | --- | --- | --- | --- |
| 1 | A confirmation that says why, with Cancel focused ([environments](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/environments.md)) | Shows the SQL; `Enter` runs it | S | T1170 |
| 2 | `EXPLAIN ANALYZE` of a write is rolled back ([plans](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/plans.md)) | Confirms, then keeps the write | S | T1173 |
| 3 | A summary of the selected cells ([results](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/results.md)) | A count of selected rows | S | T1180 |
| 4 | One changelog fragment per change ([changes](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/changes/README.md)) | Every branch edits `CHANGELOG.md` | S | T1182 |
| 5 | No database wait on the screen's thread; lock-wait and idle-transaction limits ([environments](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/environments.md)) | Several actions block; only MCP has a time limit | M | T1171 |
| 6 | `NULL`, empty and default are three things ([editing](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/editing.md)) | `NULL` is drawn and stored as empty | M | T1172 |
| 7 | Explicit pages, a count on request and an honest "more rows" ([results](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/results.md)) | A preview of one page; queries stop at a cap | M | T1174 |
| 8 | Imports are all or nothing; full exports stream and rename ([import](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/import.md), [export](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/export.md)) | Whole-table export does; CSV import and result export do not | M | T1176 |
| 9 | Pending changes listed with their SQL; a range pastes into the grid ([editing](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/editing.md)) | Staged edits; no range paste | M | T1175 |
| 10 | A config save that keeps comments, tested with two processes ([test](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/crates/core/tests/config_processes.rs)) | Comments are lost | M | T1181 |
| 11 | Unavailable menu items say why ([editing](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/editing.md)) | The context menu only | M | T1183 |
| 12 | Foreign keys followed both ways, with composite keys ([relations](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/relations.md)) | One way, one column | M | T1177 |
| 13 | CI budgets on counts and memory ([perf](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/perf.md)) | Benchmarks are manual | M | T1184 |
| 14 | Startup settings and pooler detection ([startup-sql](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/startup-sql.md), [poolers](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/poolers.md)) | Neither | M | T1178 |
| 15 | A server monitor with a lock-blocker tree ([monitoring](https://github.com/DokaDev/datarig/blob/a81365eb04a724559da31572a36890aa60c510ea/docs/site/src/guide/monitoring.md)) | Neither; take sessions and blockers only | M | T1179 |

Noted, not tasked: after an action is run from a menu a few times, name its key
once.

## Not taken

- **Per-engine parsers and function tables.** Large, and they need upkeep with
  every server release. A strict list of what may run, plus the server's own
  read-only mode, covers most of it (T1160).
- **Its own SSH client.** The system `ssh` already follows the user's
  configuration; only prompting needs fixing (T1167).
- **Held cursors, paging modes and spill files.** A row cap with pages is
  enough for an editor.
- **SQL Server, Excel and Parquet, replication views, extra plan views and
  animated relation cards.** Heavy for what they add here; Vix already shows a
  plan tree, a relations report and an ER diagram.
- **A daily update check.** Vix makes no network request the user did not ask
  for ([`spec/security`](../../../security/index.md)).
- **Its vim-keyed SQL editor, themes and which-key.** Vix has its own.

## Owning specs

[`crates/vix-db/spec`](../../../../crates/vix-db/spec/index.md),
[`spec/mcp-server`](../../../mcp-server/index.md),
[`spec/crash-reports`](../../../crash-reports/index.md),
[`crates/vix-settings/spec`](../../../../crates/vix-settings/spec/index.md) and
[`crates/vix-data-grid/spec`](../../../../crates/vix-data-grid/spec/index.md).
An earlier, narrower study of the same area is
[dbjoy](../../../comparisons/dbjoy.md).
