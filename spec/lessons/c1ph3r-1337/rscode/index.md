# Lessons from c1ph3r-1337/rscode

**Status:** research and advice (2026-12-24). Nothing here is implemented
unless its row says done. The adopted lessons are T1100–T1102 in
[`tasks.md`](../../../../tasks.md#run-cph--lessons-from-c1ph3r-1337rscode-2026-12-24);
the summary is in
[`plan.md`](../../../../plan.md#lessons-from-c1ph3r-1337rscode-assessed-2026-12-24).

**This is not the RSCode Vix studied before.**
[rokartur/rscode](../../rokartur/rscode/index.md) rebuilds VS Code; this one is a
small editor for Rust projects by another author, with the same name and a
separate code base.

*Sources: a clone of [c1ph3r-1337/rscode](https://github.com/c1ph3r-1337/rscode)
at `ca89e40e` (2026-12-24), read as data; nothing from it was built or run.
Repository facts are from the GitHub API on the same day. Vix facts are from this
repository at `2ded5958` (3.5.1). Its `Cargo.toml` and README say MIT, but there
is no license file: ideas only, no code.*

## What it is

| Topic | Fact |
| --- | --- |
| Scope | Rust and TOML only, and the README says so in its first lines |
| Size | about 13,700 lines of Rust in 23 files, 8,156 of them in `workbench.rs` |
| Toolkit | GPUI from a pinned Zed commit, as in Vix's `vix-gpui` |
| Age | created 2026-12-06; 82 commits; 0.2.1 on 2026-12-24 |
| Reach | 11 stars, one issue |
| Tests | 35 unit tests by its own count; CI runs them and Clippy on Linux |
| Releases | 24 files for Linux, macOS and Windows, from one workflow |

It has language-server help, a terminal, Git marks, a crates.io version check in
`Cargo.toml`, and themes. It has no debugger, no remote editing and no other
languages. Vix covers far more; the lessons are in how it treats rust-analyzer.

## What it teaches

1. **Tell the server to stop when the answer is no longer wanted.** Each kind of
   request (hover, completion, hints, semantic tokens) has one place per file. A
   newer request sends `$/cancelRequest` for the older one still in flight
   ([client.rs](https://github.com/c1ph3r-1337/rscode/blob/ca89e40ec75c2cc9c083d5c0d77c0b876fce05bd/src/lsp/client.rs), `next_slot_request`). Vix never sends
   that message: the string is nowhere in `crates/` or `tui/`. It throws away late
   answers, but the server still computes them.
2. **A pinned toolchain should not mean no Rust help.** On most machines the
   `rust-analyzer` on `PATH` is rustup's stand-in, which fails when the project's
   pinned toolchain lacks that component. This editor looks for a real one in the
   installed toolchains
   ([rust_analyzer.rs](https://github.com/c1ph3r-1337/rscode/blob/ca89e40ec75c2cc9c083d5c0d77c0b876fce05bd/src/lsp/rust_analyzer.rs), `find_rust_analyzer`).
   Vix recognizes the failure and shows the install command, but starts nothing.
3. **Slow start-up is not the toolkit's fault.** It reports a first window in 221
   to 237 ms on a Ryzen 9 5980HX laptop. `vix-gpui`, on the same toolkit, took
   969 ms on an M4 Max
   ([measured 2026-12-04](../../../../docs/performance/index.md)). The machines,
   systems and methods differ, so the two numbers are not a ranking; but a whole
   second deserves an explanation. One cause it found in itself was starting
   rust-analyzer twice, and on the drawing thread.
4. **Say who it is for.** "Built primarily for Rust development, not a
   general-purpose multi-language IDE" saves the wrong user an install.
5. **A taken name costs goodwill.** Its [only issue](https://github.com/c1ph3r-1337/rscode/issues/1)
   asks it to change its name, because the larger project had it first.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | Cancel a request that a newer one replaces | Done after 3.5.1 (before, late answers were only dropped on arrival) | Smaller than expected: few requests are replaced unless the server is busy. Counting them found the larger waste, a refresh of lenses and diagnostics at every key, now fixed | S–M | T1100 |
| 2 | Fall back to another toolchain's rust-analyzer | Done after 3.5.1; before, it showed `rustup component add rust-analyzer` and stopped | High for a first hour in a project with a pinned toolchain | S | T1101 |
| 3 | Find out where `vix-gpui`'s first second goes | Done after 3.5.1: about 330 ms to the first window, from 971; it was listing every installed font first | Medium: it is the first thing its users see | S to measure | T1102 |

Already in Vix: position-encoding negotiation, a size limit on server messages,
the server's log in a tab, an orderly shutdown, and visible-range semantic tokens.

Ideas to keep in a pocket:

- **Newer crate versions shown in `Cargo.toml`.** It asks crates.io for at most
  200 dependencies, four at a time, and keeps answers for a day. Vix asks the
  network nothing unprompted, so a separate language server is the better route:
  [crates-lsp](https://github.com/MathiasPius/crates-lsp) exists (MIT) and Vix can
  run a second server for one language. Not tried yet.
- **AppImages that update themselves.** It builds them with update information and
  a `.zsync` file; Vix's have neither.
- **Flatpak and Snap in the release workflow.** Vix's
  [packaging plan](../../../../docs/packaging/index.md) lists both as low
  priority; this is a compact example to look at.

## What Vix should not copy

1. **Reading a broken settings file as empty.** `AppConfig::load` uses the defaults
   when `config.json` does not parse, and the next save writes them over the file
   ([config.rs](https://github.com/c1ph3r-1337/rscode/blob/ca89e40ec75c2cc9c083d5c0d77c0b876fce05bd/src/config.rs)). Vix had the same fault until 3.5.1 (T1096).
2. **Writing straight over the user's file.** `BufferState::save` is one
   `fs::write` ([buffer.rs](https://github.com/c1ph3r-1337/rscode/blob/ca89e40ec75c2cc9c083d5c0d77c0b876fce05bd/src/editor/buffer.rs)), so a crash or a full disk
   in the middle can leave half a file. Vix writes a copy and renames it.
3. **Always skipping rustup's stand-in.** It is also skipped when the pinned
   toolchain has its own rust-analyzer, which is the best match for that project.
   T1101 keeps it first and looks further only when it fails.
4. **Benchmarks without a way to repeat them.** The numbers are in a picture. The
   conditions are given, but no script or raw data is in the repository.
5. **One file of 8,156 lines.** Vix's size check exists to prevent that.

## Risks in this reading

I read the language-server, settings, security, crates.io, watcher and release
files in full, and the 8,156-line `workbench.rs` only by search. Its performance
figures are its own and were not reproduced. The value given for T1100 is reasoned
from the protocol; the saving in Vix is not measured yet, so the task measures it
first.
