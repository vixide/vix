# Lessons from TTT

**Status:** research and advice (2026-12-15). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1048–T1050 and an
addition to T1037 in
[`tasks.md`](../../../tasks.md#run-ttt--lessons-from-ttt-2026-12-15), and
the strategic summary is in
[`plan.md`](../../../plan.md#lessons-from-ttt-assessed-2026-12-15).

*Sources: a read-only clone of
[eugenioenko/ttt](https://github.com/eugenioenko/ttt) at commit `269f6fd`
(2026-12-14), read as data (nothing from it was built or run), and the
GitHub API (read-only) for figures. Every file link below is pinned to that
commit. Vix facts are from this repository at `707d0ef1`.*

## What it is

TTT ("Terminal Text Tool") is "a real alternative to VS Code, Zed, and
Sublime that runs in your terminal. A TUI that feels like GUI. Single
binary, zero config" ([README](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/README.md)). It is the closest peer
Vix has: a terminal IDE with mouse-first menus, a command palette, Git,
language servers, a debugger and a built-in terminal. Vix already ships a
`ttt` keymap with its defaults (`crates/vix-keymap-model`).

| Fact | Evidence |
| --- | --- |
| Go 1.26 on tcell; MIT; created 2026-01-16; 2,276 commits from 134 authors (about 80 % from its maintainer); about 1,300 stars | git log, GitHub API, [go.mod](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/go.mod) |
| About 251,000 lines of Go under `internal/`, half of them tests | `wc -l` on the clone |
| TextMate grammars (its own Go port), 124 languages; Lua plugins in a sandbox with permissions; Vim and Emacs modes are plugins | [README](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/README.md#features) |
| **Open in the running editor**: with `reuseWindow`, `ttt file` hands the file to a running editor; its built-in terminal sets `TTT_FORWARD_SOCKET` so a `ttt` typed there opens in the editor that owns the terminal | [README](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/README.md#multi-folder-workspaces) |
| **Review a GitHub pull request from its URL**: `ttt https://github.com/owner/repo/pull/123` opens commit-by-commit history and the changes in its diff view | [README](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/README.md#git-integration) |
| **A command harness for agents and tests**: `--exec "key ctrl+p; type x; wait-for TEXT timeout=…; screenshot PATH; debug PATH; quit"`, `--listen` to drive a running editor over local HTTP, `--size WxH`, `TTT_CONFIG_DIR` for an isolated config; each step is acknowledged only after the redraw; any failure exits non-zero | [README](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/README.md#--exec-commands), [AGENTS.md](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/AGENTS.md) |
| **An audit-decisions ledger**: behavior that looks like a bug but is by design, won't-fix items with their reason and issue, what not to report, and how to run an audit (headless, clean config, reproduce twice, minimal repro) | [audit/decisions.md](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/audit/decisions.md) |
| Known bugs kept as tests that document them (`it.fails`), so a fix is noticed | [audit-grapheme-bugs.test.js](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/tests/functional/audit-grapheme-bugs.test.js) |
| Architecture: dependency zones, a test that keeps the core from importing the UI, and a table of **known boundary violations, each with its rule until fixed and its exit condition** | [ARCHITECTURE.md](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/ARCHITECTURE.md#known-boundary-violations) |
| Four test layers: Go unit, end-to-end on a simulated screen, functional tests through `--exec`, and a chaos monkey with deterministic replay | [README](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/README.md#testing) |
| Source control behind a provider interface, with Git and Jujutsu adapters | [ARCHITECTURE.md](https://github.com/eugenioenko/ttt/blob/269f6fdfad8d98dee6a529d8f27a2dc357b40b1a/ARCHITECTURE.md#source-control) |

## What it does well

1. **It is easy to drive.** The same command language serves its functional
   tests, its audits and coding agents, against the real binary.
2. **It records what is not a bug.** Audits do not re-report settled
   behavior, and every decision cites its reason.
3. **It fits into a terminal workflow**: files opened from its own terminal
   land in its tabs, and pull requests open from a link.
4. **It names its debts** with the condition that retires each one.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| --- | --- | --- | --- | --- | --- |
| 1 | `vix FILE` typed in Vix's own terminal opens a tab in that Vix; `--wait` makes it usable as `EDITOR` and `GIT_EDITOR` | Typing `vix` or running `git commit` in the built-in terminal starts a second Vix inside the first | High: a daily annoyance for terminal users | Medium | T1048 |
| 2 | An audit-decisions ledger, with a test per won't-fix item that still shows the behavior | Decisions are spread over specs, tasks and memory; audits and agents can re-report settled behavior | Medium | Small | T1049 |
| 3 | Review a GitHub pull request from its URL | `vix-review` reviews local changes; pull requests are not opened | Medium | Medium | T1050 |
| 4 | The harness's command set: `wait-for` with a timeout, screen text capture, a JSON dump of the App's state, a fixed size, an isolated config, and a local socket to drive a running Vix | T1037 plans a scripted session the release binaries play, without these | High for agents and audits | Folded into T1037 | T1037 |

### Already in Vix

- `vix FILE:LINE:COL`, `vix -` reading standard input, and `vix DIR` as
  the workspace (`docs/cli`).
- Multi-root workspaces with every folder sent to the language servers
  (T123f), an LSP status view (T732) and progress in the status bar.
- **Terminal key capture** toggles whether Ctrl and Alt chords reach the
  shell or the editor (T666), as TTT's shortcut forwarding does.
- A chaos monkey and an action sweep over every action
  ([`spec/test`](../../test/index.md)), crate-layer rules checked in the gate,
  and a code-smell ratchet.
- Deleting to the trash (`vix-fileops`), a Jujutsu menu, and the `ttt`
  keymap.

## What Vix should not copy

- **TextMate grammars.** Vix highlights with Tree-sitter, which also gives
  structure (folds, text objects).
- **Lua plugins.** Vix's plugins are Rhai scripts with their own trust model.
- **Interface animations.** Out of scope for Vix's terminal-first drawing.
- **A source-control provider interface for Jujutsu** — for now. Vix's Git
  panels would need it before a second backend; recorded as an idea.
- **A local HTTP control port on by default.** If T1037 adds a control
  socket, it is a Unix socket or named pipe, off by default, owner-only.

## Risks

- **Forwarding files to a running editor crosses processes.** T1048 uses an
  owner-only socket named in an environment variable that only Vix's own
  terminal sets, never a network port, and falls back to starting normally.
- **A pull-request URL is an outward request.** T1050 reads through the
  user's own `gh` login, read-only, and never comments or approves.
- **A ledger can hide real bugs.** T1049 keeps a failing-on-fix test for each
  won't-fix row, so the ledger cannot silently go stale.

## An honest comparison

TTT is younger than Vix but has many more users and contributors, and its
polish shows in workflow details rather than in breadth. Vix has more
features, specs and gates. The lessons worth taking are about fitting into a
terminal day: open files where you already are, open a pull request from its
link, and let agents drive the real editor through one documented command
language.
