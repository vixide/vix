# Lessons from Texist

**Status:** research and advice (2026-12-14). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1020–T1023 in
[`tasks.md`](../../../../../tasks.md#run-tx--lessons-from-texist-2026-12-14)
and the strategic summary is in
[`plan.md`](../../../../../plan.md#lessons-from-texist-assessed-2026-12-14).

*Sources: a read-only clone of [Umukka/Texist](https://github.com/Umukka/Texist)
at commit `ab6fa1c` (2026-12-13, crate version 0.14.1), read as data (nothing
from it was built or run), `cargo info` and the GitHub API (read-only) for
figures. Every file link below is pinned to that commit. Vix facts are from
this repository at `1c10fa12`; the two marked **probe** were checked by a
throwaway test run against `vix-editor-core` and then deleted.*

## What it is

Texist is a library, not an editor: "the text and positional state of an
editor" — UTF-8 ropes, persistent anchors and edit history — for editors that
own their own rendering, parsing and input
([README](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/README.md)).

| Fact | Evidence |
| --- | --- |
| One crate, `texist` 0.14.1 on crates.io, Apache-2.0, edition 2024, `rust-version` 1.95; canonical repository on Codeberg, mirrored on GitHub | [Cargo.toml](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/texist/Cargo.toml) |
| About 29,700 lines of Rust in `texist/src`, 4,000 in `texist/tests`; 10 runnable examples and an egui rich-text demo | the clone (`wc -l`) |
| First commit 2026-11-18; 47 commits by one author; 0 stars, 0 forks; 0.2.0 to 0.14.1 in under four weeks, most minor versions breaking (`AnchorPool` → `TrackedPool`, `u32` → `usize` coordinates, `MoveAnchor` split in two) | git log, GitHub API, [CHANGELOG](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/CHANGELOG.md) |
| Dependencies: `memchr`, `str_indices`, `unicode-segmentation`, and `unyk` (the same author's utility crate); `regex` and `caseless` optional | [Cargo.toml](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/texist/Cargo.toml) |
| 144 `unsafe` occurrences in `texist/src`, including an `unsafe` structural batch API whose contract the caller must uphold | `grep`, [semantics](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/semantics.md#checked-operations) |
| Several interchangeable backends behind capability traits: BST, adaptive and fixed sum trees, a Fenwick tree, a tracked pool; 1D and 2D (line-aware) variants; some own the text, some track positions over a caller's buffer | [architecture](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/architecture.md), [choosing a backend](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/guides/choosing-a-backend.md) |
| Coordinates are typed by unit: `ByteUnit`, `CharUnit`, `Utf16Unit`, `GraphemeUnit`; a position inside a scalar or a surrogate pair is rejected as an invalid split | [coordinates](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/guides/coordinates.md) |
| Anchors have an affinity (`Before`/`After`) and a deletion rule (`Collapse`/`Destroy`), stated as one table; ranges are two anchors; intervals support point, overlap and containment queries | [semantics](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/semantics.md#anchors), [anchors guide](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/guides/anchors.md) |
| Edit history is separate from the document: an `EditRecord` (with caller metadata) replayed by the application; linear and branching histories | [edit history guide](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/guides/edit_history.md) |
| `try_*` operations validate a whole batch before mutating; a rejected batch leaves text and anchors unchanged | [semantics](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/semantics.md#checked-operations) |
| Benchmarks replay deterministic editing sessions (text, selections, folds, diagnostics, viewport) against Ropey, Crop and `editor-core`, validate every lane's result against a reference, and publish timing, heap and p99 action latency per release | [methodology](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/benchmarks/methodology.md), [0.14.0 results](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/benchmarks/results/v0.14.0/results.md) |
| Seeded randomized tests compare each backend with a simple reference model | [tests/intervals.rs](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/texist/tests/intervals.rs) |

## What it does well

1. **Positions are first-class.** Anything that points into the text — a
   caret, a diagnostic, a fold — is an anchor that the edit itself moves,
   with a stated rule for insertions at the anchor and for deletions over it.
   Nothing is recomputed by hand after an edit.
2. **The rules are a table.** [semantics.md](https://github.com/Umukka/Texist/blob/ab6fa1c7a7cddb63ae9e301c46e7d8d89fed7aab/docs/semantics.md) gives
   the anchor rules, line rules (empty document, final LF, CR in CRLF) and
   batch rules (all entries in pre-edit coordinates, touching allowed,
   crossing rejected) in one short page.
3. **Units are types.** A byte offset and a character offset cannot be mixed
   up, because they are different types.
4. **History is data the application owns.** A record carries the
   application's metadata (for example every selection), so undo can restore
   more than the text.
5. **Benchmarks measure a session, not a call.** They replay a realistic
   trace, check the result, and report the tail (p99) as well as the total.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| --- | --- | --- | --- | --- | --- |
| 1 | Positions that follow edits: one anchor set in the buffer, moved by every insert and remove (local, undo, redo, Cowork) with affinity and a collapse-or-destroy rule | Folds are `(start_line, end_line)` pairs (`Editor`'s `folds` field in `crates/vix-editor-core/src/editor.rs`) and only Move Line adjusts them. **Probe:** with lines 2–4 folded, Enter at the top of the buffer leaves the fold on lines 2–4, so the fold's header line is hidden and its last line shows. Breakpoints (a `Vec<usize>` of lines), inlay hints, code lenses and the diagnostic, spell and word marks are plain numbers; bookmarks are path and line (`tui/src/app/bookmarks.rs::Bookmark`) | High: a fold that hides the wrong lines, or a breakpoint on the wrong line, is wrong output the user sees | Medium | T1020 |
| 2 | Undo restores every caret, not just the primary | "The history records only the primary caret, so Undo and Redo collapse the carets into it" (`crates/vix-editor-core/spec/index.md`, Multiple carets) | Medium | Small | T1021 |
| 3 | Typed offsets where units meet | Characters inside the editor, bytes from regex and Tree-sitter, UTF-16 for LSP, all `usize`; 58 `char_to_byte`/`byte_to_char` calls across `crates` and `tui/src` | Medium: stops a class of off-by-units bugs at the boundaries | Medium, done boundary by boundary | T1022 |
| 4 | A replayed editing-session benchmark with p99 per action, validated against a `String` model | `crates/vix-editor-core/benches/core_ops.rs` times single operations; the T998/T999 slope probes check growth | Medium: shows whether the anchor layer (T1020) or the rope costs typing latency | Small | T1023 |

### Already in Vix

- **A branching undo history** that never loses a branch, with inspection and
  persistence (`crates/vix-editor-core/src/history.rs`, T638), like
  Texist's `BranchingEditHistory`.
- **Grapheme walking across rope chunks**, tested on flags, ZWJ emoji and
  conjuncts at every chunk alignment (`code::RopeGraphemes`).
- **Property tests against a naive `String` model** for the buffer and the
  undo tree (`crates/vix-editor-core/tests/buffer_props.rs`,
  `undo_props.rs`, T831).
- **Content-anchored review comments**, re-placed by their text and an
  excerpt after the diff changes, and marked outdated rather than shown at a
  wrong line (`crates/vix-review/spec/index.md`, T820).
- **Exact LSP encodings** (UTF-8, UTF-16, UTF-32) and incremental sync that
  never splits a CRLF or a character (`crates/vix-lsp/spec/index.md`, T615).

## What Vix should not copy

- **Texist as a dependency, for now.** It is four weeks old, has one author
  and no users we can see, breaks its API in most minor versions, and pulls in
  a utility crate by the same author. Its `unsafe` is legal for a dependency
  under Vix's rules, but the `unsafe` batch API would put a caller contract
  on Vix's code. Ropey already holds Vix's text; the gap is the anchor layer,
  which T1020 builds in a few hundred lines over the existing rope. Look again
  if it reaches 1.0 with other users.
- **Several interchangeable backends.** A library serving many editors needs
  them; one editor needs one, chosen by measurement (T1023).
- **Switching rope for speed.** Texist's own table has Crop fastest on two
  fixtures, Texist on two and `editor-core` on one, all within about 2× of
  Ropey; nothing there justifies replacing Ropey in Vix.
- **Panicking plain wrappers beside `try_*`.** Vix code must not panic on
  user input; keep the checked form only.

## Risks

- **Anchor cost on every keystroke.** Moving every anchor on every edit is
  O(anchors). Keep anchors in sorted order so an edit touches only those after
  it, and let T1023 measure it.
- **Two sources of truth.** While a feature both keeps its own line numbers
  and an anchor, they will disagree. T1020 moves each feature over completely,
  one at a time.
- **Cowork and undo.** Remote edits must move anchors too, or a peer's edit
  will shift a fold under the local user. T1020 covers `apply_remote_edits`.

## An honest comparison

Texist is a narrow, careful library: a few weeks old, with very good written
semantics and benchmarks. Vix is a whole editor whose buffer works but
treats every position outside the caret as a plain number. The lesson is not
the code; it is the rule that **anything pointing into the text moves with
the edit**, and the one-page table of what "moves" means.
