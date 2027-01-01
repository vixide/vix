# Undo Store

Persistent undo: save a buffer's undo tree to disk and restore it on reopen.

Each saved file gets a small JSON file under `<config>/undo/` named by a hash
of its absolute path, holding the serialized [`History`] plus a hash of the
file content it corresponds to. On open, the history is restored **only** when
the stored content hash matches the file's current content, so undo is never
replayed onto text it doesn't match.

`load_with(file, content)` is `load` with the text supplied by a closure that
runs only when a saved history exists to compare it with (T749): the App
opens every file through it, so a file never edited with persistent undo on
costs no copy of its text on open (100 MB for a 100 MB file).

## Sub-specs

- [hot-exit](hot-exit/index.md): back up unsaved buffers while idle and on
  quit, and offer them back with a diff after a crash (T629)
- [persistent-undo](persistent-undo/index.md)
- [redo](redo/index.md)
- [undo](undo/index.md)

## Local History (T720)

`local_history::LocalHistory` is a second, independent store beside the undo
tree: a timestamped whole-file snapshot per save, kept under
`<config>/history/<hash of path>/<ms>.snap` (+ an optional `<ms>.label`).
`snapshot` skips a save whose text equals the newest snapshot (unless it
carries a label), refuses files over 5 MiB, and prunes past `with_keep(n)`
(the `local_history_keep` setting, default 50), dropping unlabelled snapshots
before labelled ones. `list`, `read` and `set_label` round it out. Two pure
helpers serve the host: `unified_diff(old, new)` (`@@`-grouped, 3 lines of
context) and `revert_range(current, snapshot, start, end)`, which replaces 0-based lines
`start..end` with the snapshot's text: a block changed line for line reverts
only its lines inside the range; an insertion, a deletion, or a block that
grew or shrank is reverted whole when it touches the range.
Errors are the typed `HistoryError` (`NotFound`, `Io`). The host is
`tui/src/app/ide_parity.rs`; user docs are `docs/ide-parity/index.md`.

## Retention (T1144)

Neither store forgets a file on its own, so both would grow for as long as Vix
is used and keep the text of deleted files. `retention::sweep` removes, across
the two together, what is older than `history_max_days` (default 180), then the
oldest until they hold at most `history_max_mb` (default 500); `0` sets no
limit of that kind. A labelled snapshot is counted but never removed. Only the
stores' own files are touched (a hash-named `.json`, or `<ms>.snap` in a
hash-named folder), links are not followed, and a folder goes with its last
snapshot. The App runs it once at startup on a thread of its own and says in
Messages what it removed.

A file in a remote workspace is kept under its `ssh://` (or container) name, so
a local file with the same path does not share its history.

## Revert journal (T1046)

`revert_journal` keeps, per project, the last multi-file change the App
applied, so **Revert Last Multi-File Edit** (`lsp.revert_workspace_edit`)
can undo it after a restart too. A `Journal` is the project's key (the
App's session key, so a remote workspace never shares a local folder's) and
an ordered list of `Step`s, one per thing the change did:

- `Edited { path, in_buffer, before, after }`: a file's text changed, in an
  open buffer only (left unsaved) or on disk; `before` is the whole earlier
  text (a buffer's, unsaved work included), `after` the 64-bit
  `vix_edit_plan::Fingerprint` of what the change left.
- `Created { path, after }`, `Renamed { from, to }` and
  `Deleted { path, before }` (a file a create or rename overwrote is
  recorded as deleted first).

`JournalStore` keeps one `<hash of the project key>.json` per project in
`<state>/revert/`, where `<state>` is Vix's state directory
(`vix_fileops::state_dir`: `$XDG_STATE_HOME/vix`, else
`~/.local/state/vix`). It holds file contents, so it has Local History's
owner-only permissions: the directory is created `0700` and the file written
atomically `0600` (`vix_fileops::write_atomic_private`). `save` replaces
the project's journal; `load` returns it, or none when it is missing,
unreadable, of another format or another project's; `clear` removes it.

**Size cap.** A journal whose JSON is over the store's cap, 16 MiB
(`MAX_JOURNAL_BYTES`; `with_cap` for tests), is not kept: `save` returns
`JournalError::TooLarge` and removes the project's older journal too, so a
revert never undoes a change other than the last. The App applies the change
anyway and says in Messages that it cannot be reverted. The App's side
(recording every edit plan, the checks before a revert) is specified in
[`vix-edit-plan`](../../vix-edit-plan/spec/index.md#reverting-the-last-change-t1046).

Tests: `revert_journal::tests` (a round trip per project and `clear`, the
cap dropping the older journal, a corrupt or foreign journal read as none,
and the `0700`/`0600` permissions on Unix).

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Snapshot ids search upward from the clock with a bounded range and fail with an I/O error if none is free; the snapshot size uses `u64::try_from`; the prune count and diff headers are plain arithmetic under `RCA-EXC-2` expectations. `revert_range` returns `Result<String, HistoryError>`: a start at the top of `usize`, or a diff range outside the lines it diffed, is `HistoryError::Range { figure }`, never an empty line or an empty block. No fallbacks are declared.
