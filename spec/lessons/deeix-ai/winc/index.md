# Lessons from Winc

**Status:** research and advice (2026-12-23). Nothing here is implemented
unless its row says done. The adopted lessons are T1081 and a sharper T996 in
[`tasks.md`](../../../../tasks.md#run-winc--lessons-from-winc-2026-12-23); the
summary is in
[`plan.md`](../../../../plan.md#lessons-from-winc-assessed-2026-12-23).

*Sources: a shallow clone of [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)
at `7900805e` (2026-12-23), read as data; nothing from it was built or run.
Repository facts are from the GitHub API on the same day. Many code comments
are in Chinese and were read directly. Vix facts are from this repository at
`98f5500e`. Winc is GPL-3.0-or-later: this page takes ideas only, no code.*

## What it is

Winc is a desktop code editor in Rust, drawn on the CPU by its authors' own
toolkit (CPUI), for macOS, Linux and Windows. It sells speed and small memory,
and covers LSP, Git, a terminal, SSH remotes, previews and plugins
([README](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/README.md)).

| Fact | Evidence |
| --- | --- |
| Created 2026-11-04; 6,106 stars, 532 forks, 43 open issues of 1,725 filed; two people made most of the commits (2,495 and 1,199) | GitHub API |
| About 637,000 lines of Rust in 20 or so crates, split by responsibility | counted from the clone, [README](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/README.md) |
| Its own figures, on macOS: 95 ms to the first frame, 35 MB with a 100 MB file open, 1.0 ms from key to frame | [README](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/README.md); not reproduced here |
| A competitor's figures: 72 MiB peak and 53 MiB settled footprint with the VS Code source open, the lowest of the five editors measured | [RSCode benchmark](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/port/results/project/benchmark.md); that machine's load was 13 to 84, so ignore its times |
| `cargo xtask bench` holds budgets for start, idle memory, scrolling and typing | [bench.rs](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/xtask/src/bench.rs) |
| 9,548 Vim cases with results recorded from a real Vim 9.1 | [fixtures](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/crates/winc-vim/fixtures), [vim.rs](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/xtask/src/vim.rs) |
| Clippy refuses direct file access in three crates, so remote paths cannot be bypassed | [clippy.toml](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/crates/winc-app/clippy.toml) |

## What it does well

1. **The build enforces the remote file layer.** A path in Winc may be on
   another machine, so `clippy.toml` lists 30 or so `std::fs` and `Path` methods
   as disallowed, each with the reason and the replacement. Code that really
   means this machine says so with an `allow` and a reason.
2. **Vim is the oracle for Vim mode.** Cases are generated from combinations of
   operators, motions, counts and registers. A tool runs each through
   `vim` and commits the text, cursor and registers it got. Tests replay the
   recordings, so no contributor needs Vim installed. A deliberate difference
   sits in [its own file](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/crates/winc-vim/fixtures/differences.cases) with
   both results and the reason; there is one.
3. **Random keys with a fixed seed.** A test types random key sequences and
   checks invariants; a failure prints the seed and step to replay it
   ([random_keys.rs](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/crates/winc-vim/tests/random_keys.rs)).
4. **Budgets explain themselves.** Each limit has a comment saying where the
   number came from and when to measure it again.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | Make the build refuse workspace file access that skips the authority | `vix-authority` lists by hand the calls that stay local; no test guards the list. Two calls have already slipped past it (below) | High: on a remote workspace the wrong machine's files are read, and in one case written | M | T1081 |
| 2 | Record thousands of Vim cases, replay them everywhere | The T844 table checks its rows against a real Vim in one CI job; T996 asks for 200 recorded cases and is open | High for Vim users: T844's much smaller table already found the T846 bugs | M | T996, sharpened |

**The two calls that slipped past**, found by reading the code and not
reproduced on a remote host:

- `tui/src/app/commit_cleanup.rs::clean_staged_file` (T938, added after the
  T710 routing) reads and **writes** `self.root.join(rel)` with `std::fs`. On a
  remote workspace the read normally fails, so the cleanup silently does
  nothing. If the same path exists on this machine, which is common with
  containers and WSL, it rewrites the local file instead.
- `tui/src/app/git.rs::gutter_base_text` reads the `disk` gutter base with
  `std::fs`, so on a remote workspace the marks compare with nothing or with a
  local file of the same path.

Already like Vix, so nothing to do: line breaks that match compilers and Git
(T1036), budgets with a checker (T886, T901), tests of changed crates and
their dependents (`scripts/check --tier fast`), Windows paths without the
`\\?\` prefix (`dunce`), and a viewer for files too big to edit.

Ideas to keep in a pocket, with no task until someone asks:

- **Pinyin in the palette.** Winc matches Chinese labels by their pinyin, so a
  Chinese user need not switch input method to find a command. Vix has Chinese
  locales and no such match.
- **Seeded random keys for the modal engine**, if T996 leaves gaps.

## What Vix should not copy

1. **A toolkit of its own.** CPUI explains much of Winc's speed, and is a second
   product to maintain. Vix draws through ratatui and thin front ends.
2. **"One or two tests per feature, zero is fine."** The
   [contributing guide](https://github.com/DEEIX-AI/Winc/blob/7900805e7591f38e3ca99f41bf35db7efff9100d/.github/CONTRIBUTING.md) asks for few tests. Vix's gate
   and mutation work go the other way, on purpose.
3. **A contributor licence agreement**, and drafts closed after seven days. Winc
   gets hundreds of pull requests; Vix does not need the friction.
4. **An in-app updater.** Vix leaves updates to package managers.
5. **Any Winc code.** GPL-3.0-or-later does not fit Vix's licence.

## Risks in this reading

Winc is seven weeks old and changes daily, so details will date. I read its
README, contributing guide, build configuration, Vim tooling and benchmark
code, not the whole tree. "No such thing in Vix" means a search found none.

## An honest comparison

| Area | Winc | Vix |
| ---- | ---- | --- |
| Surface | A desktop app | A terminal app, and seven experimental or candidate GUIs |
| Adoption | 6,106 stars in seven weeks | Far smaller |
| Vim evidence | 9,548 recorded cases | One table, checked against Vim in CI |
| Remote file safety | Enforced by the linter | By convention, with two misses |
| Rules | `unsafe` denied by default, allowed where marked | `unsafe` forbidden, pedantic lints everywhere |
| Breadth | Editor, Git, terminal, previews, plugins | Also a database workbench, Org, HTTP and FHIR clients, fourteen keymaps |
