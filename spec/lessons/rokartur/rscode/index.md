# Lessons from RSCode

**Status:** research and advice (2026-12-23). Nothing here is implemented
unless its row says done. The adopted lessons are T1085 and T1086 in
[`tasks.md`](../../../../tasks.md#run-rsc--lessons-from-rscode-2026-12-23); the
summary is in
[`plan.md`](../../../../plan.md#lessons-from-rscode-assessed-2026-12-23).

**RSCode is VSRustium under a new name.** The old address redirects to the same
repository. Vix [studied it on 2026-12-02](../../vsrustium/index.md) and adopted
T886–T895. This page covers only the three weeks since.

*Sources: a shallow clone of [rokartur/rscode](https://github.com/rokartur/rscode)
at `048931a5` (2026-12-23), read as data; nothing from it was built or run.
Repository and issue facts are from the GitHub API on the same day. Vix facts
are from this repository at `98f5500e`. RSCode is Apache-2.0: ideas only, no
code.*

## What changed since 2026-12-02

| Topic | Then | Now |
| --- | --- | --- |
| Name | VSRustium | RSCode |
| Licence | MIT | Apache-2.0 ([LICENSE.txt](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/LICENSE.txt)) |
| Stars, forks, open issues | 675, 35, 42 | 15,335, 971, 475 |
| Target | VS Code 1.148.0 | VS Code 1.151.0; 419 of 442 covered parts match by its own count |
| Windows | not covered by the first study | released, x64 only in 1.151.0.5 |
| Agent cost, its own estimate | about $9,200 | about $11,250 |
| Compared with | VS Code | VS Code, Zed, Winc and Wu ([performance.md](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/docs/performance.md)) |

## What the three weeks teach

1. **Windows users meet the console window first.** RSCode is a windowed program,
   so each `curl` or `git` it started opened a console window. At least a dozen
   issues report it, among them
   [#339](https://github.com/rokartur/rscode/issues/339),
   [#487](https://github.com/rokartur/rscode/issues/487),
   [#524](https://github.com/rokartur/rscode/issues/524) and
   [#652](https://github.com/rokartur/rscode/issues/652), and two related ones were still
   open on the day of this study. The fix is one helper that every start of a program goes
   through ([its `lib.rs`](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/native/crates/exthost/src/lib.rs),
   `hide_console`). [Wu](../../dstrml/wu/index.md) and
   [Winc](../../deeix-ai/winc/index.md) needed the same.
2. **A parity score is not the user's experience.** The README says 419 of 442
   parts match, while users report crashes and hangs, and one asks
   [whether anyone tests before pushing](https://github.com/rokartur/rscode/issues/834).
   The checks compare features on the maintainer's Mac; the reports come from
   other machines.
3. **Demand is for remote work.** The most-wanted issue, by a wide margin, is
   [Remote-SSH](https://github.com/rokartur/rscode/issues/28), which RSCode left out
   on purpose. Vix has it, and could say so more loudly.
4. **A test command that ran nothing must not pass.** Its
   [cargo-test](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/port/tools/checks/cargo-test) wrapper fails when the filter matches
   no test, because an agent reads "ok" and moves on.
5. **Instructions are loaded when needed.** The agent file is 65 lines and points to
   [a table](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/docs/README.md) from the code being changed to the page to read,
   with a list of shared helpers to reuse.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | No console windows from a desktop front end on Windows | All seven GUIs are built with `windows_subsystem = "windows"`, and no code sets `CREATE_NO_WINDOW` (searched), so by Windows's rules each `git`, search or language server start opens a console. **Not seen on a real Windows machine yet** | High for the released Windows GUI: it would be the first thing a user sees | S–M | T1085 |
| 2 | A test filter that matches nothing fails | `cargo test <typo>` reports success with 0 tests; `scripts/check-docs` checks only the filters written in `agents/workflow.md` | Medium: agents run filtered tests all day | S | T1086 |

Already in Vix, from the first study or before: budgets that fail (T886), peak
and settled memory (T887), a closest-check table (T1047), an existing-owner
search (T927), make a test fail first (`spec/test`), docs that cite symbols
(T894).

Ideas to keep in a pocket:

- **A memory soak.** [memory-soak](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/port/tools/perf/memory-soak) repeats a
  workload and fails when the last rounds use over 1.3 times the memory of the
  early ones. Vix bounds each cache in tests (T830), but does not watch the
  whole process over a long session.
- **Benchmark Vix's GUIs beside Winc and Wu** the next time T892's run is
  repeated.

## What Vix should not copy

The first study's list stands: no 1:1 clone, no JavaScript extension host, no
single giant crate. New since then:

1. **Releasing to thousands before the platform is tested.** Vix marks its Windows
   GUI a candidate until it has real-window evidence (T871). Keep that.
2. **Publishing benchmark times from a busy machine.** The five-editor run had a
   load of 13 to 84. Its memory figures are useful; its times are not.
3. **A name close to someone else's product.** The project changed its name within
   a month. The reason was not found in the repository, so this is a caution,
   not a finding.

## Risks in this reading

I read the documents, scripts and issue titles named above, not the code in
general. Issue counts mix bugs, requests and duplicates, and grow with
popularity.
