# DB sessions — design notes and remaining milestones

Status: **core implemented.** The workbench uses **embedded [sqlx] drivers**
(`db::session`) for a persistent per-connection session: typed result sets, real
driver errors, and no dependency on client tools being installed.

[sqlx]: https://crates.io/crates/sqlx

## What is implemented

- `db::session::Session` — one sqlx connection per workbench
  connection (the engine's own `PgConnection`, `MySqlConnection` or
  `SqliteConnection` behind the private `conn::Conn` enum since T787; it was
  the runtime `Any` connection before), owned by a dedicated worker thread running a current-thread
  tokio runtime. `Session::run(sql)` exchanges one request for one reply over
  channels, so the TUI stays synchronous. `Session::execute(sql)` runs a
  statement for its effect and returns the rows it affected (the
  staged-change commit needs exactly one per statement, T777; `MySQL` reports
  matched rows, since sqlx connects with `CLIENT_FOUND_ROWS`). Dropping the
  `Session` closes the channel and the worker closes the connection cleanly.
- Statements execute via `raw_sql` + `AssertSqlSafe` (the workbench runs
  exactly what the user typed — sqlx's dynamic-SQL opt-in, not an injection
  hazard). Cells are the server's own text, which `raw_sql` gets for every
  type on PostgreSQL (simple query protocol) and MySQL (`COM_QUERY`), and a
  `SQLite` value's storage class; non-UTF-8 bytes show as `\x` hex and
  `NULL` renders empty (T787; see "Column types" in [index.md](index.md)).
- URLs come from `db::connect::url` (`sqlite:…?mode=rwc`,
  `postgres://user:pass@host:port/db`, `mysql://…`), with the password
  percent-encoded and living only in that in-memory string.
- **Transactions and savepoints work today** by executing `BEGIN` /
  `SAVEPOINT` / `COMMIT` / `ROLLBACK` from the query editor — state persists
  across statements (`tui/tests/db_smoke.rs::transactions_span_statements_in_the_workbench`).
- **Transaction UI (M2)** — a client-side `TxState { None, Open, Aborted }` is
  read from executed statements and errors (`note_tx`; see "Transaction
  state" in [index.md](index.md)), badged in the editor pane title (`TX` /
  `TX!` / `TX?`), and surfaced as **DB → Begin / Commit / Rollback** menu
  items. Inside an open transaction the write-confirmation gate is relaxed
  (the change is provisional and `ROLLBACK` can undo it). See
  `tui/tests/db_smoke.rs::transaction_state_badge_and_relaxed_confirm`.

## Milestones

The M2–M7 roadmap is complete; each milestone is summarized below.

**Async queries + cancellation (M3) — done.** `Session` gained non-blocking
`send`/`poll` (alongside the still-synchronous `run` used for fast internal
catalog/commit queries) and a `restart` that reconnects on a fresh connection.
User statements (`F5`) and `EXPLAIN` (`F6`/`F7`) now run asynchronously: the
Browser holds a `pending_query`, the host drains it each tick via
`poll_db_query` (like `poll_http`), and the editor title shows an elapsed
indicator while it runs. The workbench is busy until the reply lands (only
`Ctrl+C` responds). `Ctrl+C` cancels by abandoning the worker — its result is
discarded when it finally arrives — and reconnecting so the UI is usable
again; this is universal across engines (no `pg_backend_pid` juggling) at the
cost of losing transaction state and not truly interrupting a server-side
query. See `tui/tests/db_smoke.rs::async_query_runs_off_the_event_loop_and_cancels`.
Since T774 this reconnect is the fallback: on PostgreSQL and MySQL the session
records its backend id at connect (`Session::cancel_handle`), and `Ctrl+C`
first asks the server to stop the statement over a short-lived second
connection, keeping the session and its transaction (see "Cancel and error
positions" in [index.md](index.md)).

**Streaming results (M4) — done.** The worker fetches with `fetch` (a row
stream) instead of `fetch_all` and forwards the result as `Chunk`s over the
reply channel: a `Head` (column names), then `Rows` batches of up to `BATCH`
(512), then `Done(truncated)`. `Session::run` drains chunks into a full `Table`
for internal callers; the async path ([`poll_query`]) appends each batch to the
grid (`Grid::append_rows`) so rows show up progressively, capped at `MAX_ROWS`
(20,000) with a "truncated" note (`msg.db_rows_truncated`). Cancellation
(abandon + reconnect) discards any un-drained chunks. See
`tui/tests/db_smoke.rs::large_result_streams_in_batches`. A future refinement is
true server-side pagination (Postgres `DECLARE … CURSOR`; `FETCH n` on
scroll-to-bottom) rather than a fixed cap.

**Staged cell edits (M5) — done.** On an editable grid (a table preview whose
primary key `primary_key_sql` resolves; no PK ⇒ read-only), `i` edits the
selected cell into a staged map `(row, col) → (original, new)`, shown
bold-yellow in the grid. `W` commits: each edited row becomes an `UPDATE … WHERE
pk = …`, re-checked against the loaded values for optimistic conflict detection
(`msg.db_edit_conflict`), all wrapped in one `BEGIN`/`COMMIT` (a savepoint
inside the user's own transaction, T1164; rollback on any error), then the
preview refreshes. See
`tui/tests/db_smoke.rs::staged_cell_edits_commit_in_a_transaction`. T777 grew
this into staged inserts and deletes (`db::staging`); see the dbjoy section of
[index.md](index.md).

**SSH tunnels (M6) — done.** `Connection` gained
`ssh_host/ssh_user/ssh_port/ssh_identity`. When `ssh_host` is set (server
engines only), `finish_connect` calls `db::tunnel::open`: it reserves a free
local port (bind `127.0.0.1:0`, drop the listener), spawns
`ssh -N -o ExitOnForwardFailure=yes -L <local>:<db_host>:<db_port> [user@]host`
(adding `-p`/`-i` when set), waits for the local port to accept a connection,
and the URL is built with `connect::url_via_local` against `127.0.0.1:<local>`.
The `Tunnel` owns the `ssh` child and kills it on drop, so its lifetime is tied
to the connection (disconnect tears it down). The `ssh` argument construction
is pure and unit-tested; only `open` spawns a process. See
`tui/tests/db_smoke.rs`/`db::tunnel` tests.

**Credential waterfall (M7) — done.** A server connection resolves its
password before prompting (`db::secret::resolve`, called from the background
connect worker): first the per-connection `password_command` (any command that
prints the secret — `pass show db/prod`, `op read …`), then the OS keyring —
the native Security framework on macOS, Credential Manager on Windows, and
`secret-tool lookup` on Linux; only on a miss does it fall back to the prompt.
The connection form adds a **Password cmd** field and a **Save to keyring**
toggle — when set, a prompted password is stored back (natively, or
`secret-tool store` with the secret on stdin) on a successful connect, so later
connects skip the prompt. No backend puts the secret on a process argument
list. The Linux command *construction* (`secret_tool_lookup` /
`secret_tool_store`) is pure and unit-tested. sqlx does not read `~/.pgpass` /
`~/.my.cnf`, so those are deliberately not part of the waterfall.

**The OS keyring is opt-in (T639).** Until `db::secret::use_system_keyring` is
called, keyring lookups find nothing and stores save nothing, so a server
connection goes straight to the prompt. `vix` and each desktop GUI call it at
startup, beside `clipboard::use_system`; the test suite never does, so no test
waits on the host's keyring (a macOS Keychain lookup can take seconds) or
reads a real credential.

**The keyring store is chosen by the App (T790).** On macOS and Windows this
crate depends only on `keyring-core` (keyring 4's library) and builds a
`keyring_core::Entry` from its process-default store; it never picks a store.
The binaries call `vix::use_system_keyring`, which installs the one platform
store (`apple-native-keyring-store`'s login Keychain, or
`windows-native-keyring-store`'s Credential Manager) with
`keyring_core::set_default_store` and then calls
`db::secret::use_system_keyring`. Entries keep keyring 3's naming (macOS: a
generic password with service `vix-db` and account = the connection name;
Windows: target `<account>.vix-db`), so passwords saved before T790 are still
found. Linux is unchanged: `secret-tool`, no keyring crate.
