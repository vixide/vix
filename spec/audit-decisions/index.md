# Audit decisions

An audit (by a person or an agent) of Vix finds behavior that looks wrong
and is not. This ledger lists that behavior, so a report spends no one's
time on it: what is **by design**, what **won't be fixed** for now, and
what **not to report** at all. Each by-design or won't-fix row names the
task, spec or commit that decided it, and a test that shows the behavior
today and fails when it changes. When a row's test starts failing, the
decision changed: update or remove the row in the same commit.

Read it before reporting a bug (`AGENTS.md`, "Before reporting a bug").

## Running an audit

1. **The real binary.** Build it (`cargo build --release`, or the one a
   release installs) and run that, not a test harness or a debug build with
   extra checks.
2. **A clean config.** Start with an empty home so no setting, keymap,
   theme or saved session of yours is in play:
   `HOME=$(mktemp -d) XDG_CONFIG_HOME= XDG_STATE_HOME= vix`. Name any
   setting a finding depends on.
3. **Reproduce it twice**, from a fresh start each time. A finding seen once
   is a note, not a report.
4. **A minimal repro.** The fewest steps and the smallest file that show it,
   the version (`vix --version`), the terminal and the OS.
5. **Check this ledger**, then the ledgers it points to below.

## The ledger

<!-- audit-decisions:start -->
| Id | Kind | Behavior | Reason | Decided by | Test |
| -- | ---- | --------- | ------ | ---------- | ---- |
| AD-1 | by design | `vix --mcp` refuses to read `.env` files, key files and other secret paths by name, even inside the project | An MCP client is another program; a secret file is never handed to it, whatever it asks | [`spec/mcp-server`](../mcp-server/index.md) | `crates/vix-mcp-server/src/workspace.rs::read_text_refuses_secrets_binaries_and_large_files` |
| AD-2 | by design | In text it returns, `vix --mcp` redacts `password = "…"` but leaves `password: String,` alone | A value followed by `,` or `)` is code (a field or a parameter), not a secret | T1067 | `crates/vix-mcp-server/src/redact_tests.rs::password_assignments_lose_their_value_but_code_keeps_its_types` |
| AD-3 | by design | `vix --mcp` refuses every request before `initialize` except `ping` | The MCP protocol order; a client that skips it gets an error, not a guess | [`spec/mcp-server`](../mcp-server/index.md) | `crates/vix-mcp-server/src/tests.rs::requests_before_initialize_are_refused_but_ping_works` |
| AD-4 | by design | Under the Vi keymap a change such as `ciw` plus the typed text is one undo step, not a word at a time | Vi's undo unit is the change; the word-at-a-time grouping is for the other keymaps | T1025 | `tui/tests/integration/modal.rs::ciw_is_repeated_and_undone_as_one_change_under_vi` |
| AD-5 | won't fix | Cleanup before commit skips a partly staged file, a deleted one and an unstaged one | Cleaning a partly staged file would stage its unstaged hunks too; it is skipped whole and named in a Messages warning | T938, [git panel](../../crates/vix-git/spec/git-panel/index.md) | `crates/vix-git/src/lib.rs::cleanup_targets_skip_partly_staged_deleted_and_unstaged_files` |
| AD-6 | by design | With `hot_exit` off, Vix writes nothing to the hot-exit store, even with unsaved tabs | Off means off: no copy of unsaved text on disk | [hot exit](../../crates/vix-undo-store/spec/hot-exit/index.md) | `tui/src/app/tests_r3_hot_exit.rs::a_failing_store_is_reported_once_and_hot_exit_off_never_writes` |
| AD-7 | by design | A Cowork guest cannot type into a shared terminal until the host allows input | A shared terminal runs commands as the host, so it is read-only by default | T697, [`spec/cowork`](../cowork/index.md) | `tui/tests/integration/cowork.rs::a_shared_terminal_is_read_only_until_the_host_allows_input` |
| AD-8 | won't fix | Cowork chat is gone when the session ends; there is no history | Chat history beyond the session is out of scope for v1 | [`spec/cowork`](../cowork/index.md) "Out of scope for v1" | `tui/tests/integration/cowork.rs::session_chat_goes_both_ways_and_ends_with_the_session` |
| AD-9 | by design | **Help → Report a Crash** shows the whole report read-only and asks before anything leaves the machine | Nothing is sent without being seen and agreed to | [`spec/crash-reports`](../crash-reports/index.md) | `tui/tests/integration/panels.rs::report_a_crash_shows_the_report_read_only_and_asks_first` |
| AD-10 | won't fix | `scripts/bench-budgets` gives no verdict (exit 3) when the 1-minute load is over its limit, and no CI step runs the benches | Timings from a loaded or shared machine are noise; T1068's trial spread was 29 % | T1068, [`spec/test`](../test/index.md) "Benchmarking" | `scripts/test-bench-budgets` |
<!-- audit-decisions:end -->

Kinds: **by design** (it is meant to work this way), **won't fix** (a
known limit that is not being worked on, with its reason), **not to
report** (below; no test needed).

## Not to report

- Rows marked **won't** in the IDE parity ledger
  ([`spec/ide-parity`](../ide-parity/index.md), "Won't do") and **left out by
  decision** in the VS Code migration ledger
  ([`spec/vscode-migration`](../vscode-migration/index.md)): each says why.
- A benchmark number from a busy machine, or one that is microseconds off
  ([`docs/performance`](../../docs/performance/index.md), "Reading the numbers").
- A GUI front end (`gui/`) lacking a feature the terminal App has: the
  front ends trail it, and their specs say what each has.
- A difference from another editor that its "Vix for … users" guide already
  names.

## The check

`scripts/check-docs` reads the table between the `audit-decisions`
markers and fails when a row has an unknown kind, no "Decided by", or, for
a by-design or won't-fix row, no test: a `<path>.rs::<name>` citation of a
function marked `#[test]` in that file, or a `scripts/test-*` script that
exists. The citation check that runs on every page fails when a cited
function is gone. Both run a self-test first.
