# Lessons from Kuana

**Status:** research and advice (2026-12-14). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1036–T1041 in
[`tasks.md`](../../../tasks.md#run-ku--lessons-from-kuana-2026-12-14) and
the strategic summary is in
[`plan.md`](../../../plan.md#lessons-from-kuana-assessed-2026-12-14).

*Sources: a read-only clone of
[berkayakin/kuana-editor](https://github.com/berkayakin/kuana-editor) at
commit `c65d7f4` (2026-12-13, version 0.4.2), read as data (nothing from it
was built or run), and the GitHub API (read-only) for figures. Every file link
below is pinned to that commit. Vix facts are from this repository at
`fcf93f3e`; the one marked **probe** was checked by a throwaway test run
against `vix-editor-core` and then deleted.*

## What it is

Kuana is "a fast, beautiful code editor, written in Rust and drawn by your
GPU": a GPUI desktop IDE in the JetBrains style with language servers, a
debugger, Git, a Test Explorer, databases, remote development over SSH, WSL
and containers, AI agent sessions, and Zed extensions
([README](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/README.md)).

| Fact | Evidence |
| --- | --- |
| Created 2026-10-13; 662 commits, 653 by one author; 33 stars, 6 forks; version 0.4.2 | git log, GitHub API |
| MIT OR Apache-2.0; edition 2024; `rust-version` 1.100; GPUI 0.3 | [Cargo.toml](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/Cargo.toml) |
| About 153,000 lines of Rust: the app in `src/`, plus `kuana-core` (no GPUI; shared with the remote server), `kuana-os` and `kuana-server` | [architecture](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/docs/architecture.md) |
| macOS used daily; Windows stable; Linux beta, `.tar.gz` only; builds not yet signed, updates signed (minisign) | [README](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/README.md#known-limitations) |
| Ropey built **without** `unicode_lines`: "Lines end only at LF, as tree-sitter, Git and folds count them" | [Cargo.toml](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/Cargo.toml) (the `ropey` entry) |
| Published comparison with Zed: launch 327 ms vs 403 ms, resident memory 168 MB vs 228 MB, 10 threads vs 26, idle CPU 0.1–0.2 % vs 0.2–0.3 %, with the method | [README](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/README.md#why-kuana) |
| An **autopilot**: the real app plays a script of keys and actions (`KUANA_AUTOPILOT=<file>`); the same mechanism records the README demo and drives every release build through its main areas on macOS, Windows and Linux in CI, with screenshots kept | [smoke.yml](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/.github/workflows/smoke.yml), [smoke.autopilot](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/scripts/smoke.autopilot) |
| Terminal **shell integration** in zsh, bash and fish: each command marked with its exit status, jump between commands, copy one command's output | [editing](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/docs/editing.md#terminal-shell-integration) |
| Restored tabs "aren't read from disk until you look at them" | [README](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/README.md#why-kuana) |
| Claude Code (`/ide`) and Gemini CLI run in its terminal connect to the editor, see the selection and propose edits as diffs | [README](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/README.md#whats-inside), [claude_ide.rs](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/src/claude_ide.rs), [gemini_ide.rs](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/src/gemini_ide.rs) |
| Zed's extension format: grammars and the extension's own code run sandboxed as WebAssembly (wasmtime); its own signed extension registry | [extensions](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/docs/extensions.md) |
| A "Known limitations" section in the README, kept current | [README](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/README.md#known-limitations) |
| Conventions with a test behind them: UTF-8 byte offsets everywhere; every theme has every color; key bindings in one file, checked for conflicts; shortcuts in the UI come from the keymap | [CONTRIBUTING](https://github.com/berkayakin/kuana-editor/blob/c65d7f40772557148d6c92fc10376e2dbc8357d4/CONTRIBUTING.md#conventions) |

## What it does well

1. **It agrees with the tools around it.** One line-break rule, the one
   Tree-sitter, Git and language servers use, written beside the
   dependency.
2. **It tests the shipped binary.** Every release build is started on all
   three platforms and driven through the main areas by a script, and the
   same script format makes the demos.
3. **It is honest in public.** Measurements against a peer with the method,
   and a list of what people expect that is not there yet.
4. **Its terminal knows about commands**, not only characters.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| --- | --- | --- | --- | --- | --- |
| 1 | Lines end where language servers, Git and Tree-sitter end them | `ropey = "1.6"` with default features, so a form feed, VT, NEL, U+2028, U+2029 and a lone CR also end a line. **Probe:** for `a<FF>b\nc\n` (and the same with U+2028, NEL or a lone CR) `Code` counts 4 lines where Git and Tree-sitter count 3, and its line 1 is `b`; a server's line 1 is `c` for all of them except the lone CR, which language servers also count. `lsp_pos_to_char` (`tui/src/app.rs`) maps a server's line through the rope's lines, so diagnostics, go-to-definition and edits land one line off for every such character above them; form feeds are common in GNU C and Emacs Lisp | High: wrong positions | Small | T1036 (done) |
| 2 | A scripted session the real binaries play, used for demos and a release smoke on Linux, macOS and Windows | `tui/tests/e2e_tmux.rs` drives the TUI on Unix; demos are VHS tapes; no run of the shipped GUI builds on all three systems | Medium–high: catches a build that does not start or draw | Medium | T1037 |
| 3 | Terminal shell integration (command marks, exit status, jump, copy output) | Not in `crates/vix-terminal` | Medium | Medium | T1038 |
| 4 | Restored tabs read on first view | Session restore reopens every file at start (`crates/vix-session/spec/index.md`) | Medium for big sessions; measure first | Small | T1039 |
| 5 | Claude Code and Gemini CLI in the built-in terminal see the selection and open diffs in the editor | Vix runs agents natively and over ACP (`vix-acp`), and is an MCP server; the CLIs' IDE companion protocols are not served | Medium: many users run these CLIs in a terminal | Medium | T1040 |
| 6 | A "Known limitations" list in the README | Limits are spread over the IDE parity ledger and specs | Medium: sets expectations in the first minute | Small | T1041 |

### Already in Vix

- **Measured comparison with Zed and others**: `scripts/bench-compare`
  (T900) records launch, readiness, idle CPU and memory of the whole process
  tree.
- **Project trust**: scripts, language servers and agents ask before running
  in an untrusted folder (`vix-project-env`, `vix-script`, `vix-lsp`).
- **Crash reports** saved locally ([`spec/crash-reports`](../../crash-reports/index.md)).
- **Missing language servers** name how to install them (`vix-lsp`).
- **Database workbench, remote editing, a test runner, local history and hot
  exit**, each with its own spec.
- **Key hints from the active keymap** (T994) and **an idle loop that draws
  only when something changed** (`crate::frame_gate`).

## What Vix should not copy

- **A GPU-only front end.** Vix's terminal app is its core; its GUIs draw the
  same cells.
- **Zed's extension format through wasmtime** — for now. It would bring
  Zed's language registry, but adds a WebAssembly runtime and a second
  extension model beside Vix's scripting. Recorded as an idea; revisit with
  the maintainer if language coverage becomes the limit.
- **A self-updater.** Vix ships through cargo, Homebrew, npm and Linux
  packages, which update it.
- **Built-in linters for one ecosystem** (oxc for JavaScript): language
  servers do this in Vix.
- **The visual effects** (islands, transitions): out of scope for a terminal
  editor.

## Risks

- **Changing line breaks changes line numbers** in files that contain the
  rare characters. T1036 lists which characters stay text and tests every
  consumer (gutter, go to line, LSP, Tree-sitter, Git hunks, search results).
- **Smoke scripts that sleep** are flaky under load (see the gate flakes of
  2026-11-26). T1037 waits for screen states, not fixed times.
- **Shell integration edits the user's shell startup.** T1038 injects it per
  session, never writing to dotfiles.

## An honest comparison

Kuana is two months old and already broad, with careful engineering notes.
Vix is broader and older, terminal-first and spec-driven. The most valuable
lesson is the smallest: decide what a line is the way every other tool does.
The rest are habits worth taking: run the real build on every platform, and
say plainly what is missing.
