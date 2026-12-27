# Lessons from Fulgur

**Status:** research and advice (2026-12-27). Nothing here is implemented
unless its row says done. The adopted lessons are T1118–T1136 in
[`tasks.md`](../../../../tasks.md#run-fulg--lessons-from-fulgur-2026-12-27);
the summary is in
[`plan.md`](../../../../plan.md#lessons-from-fulgur-assessed-2026-12-27).

*Sources: a clone of
[fulgur-app/Fulgur](https://github.com/fulgur-app/Fulgur) at `415189d`
(2026-12-27, version 1.0.0), read as data; nothing from it was built or run.
Repository figures are from the GitHub API on the same day. Vix facts are from
this repository at `96408eb5`. A fault marked **tested** was reproduced there
with a throwaway test; one marked **read** was traced in the code and not run.
Fulgur is Apache-2.0; this study takes ideas, not code.*

## What it is

Fulgur calls itself a fast, native text editor with end-to-end encrypted sync
that you can host yourself. It is deliberately not an IDE
([readme](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/README.md)).

| Topic | Fact |
| --- | --- |
| Front end | One desktop app for macOS, Windows and Linux on GPUI |
| Features | Tree-sitter highlighting, Markdown preview, CSV table, log follow, SSH editing, file sharing between devices, session restore, portable build |
| Size | about 127,000 lines of Rust, tests included |
| Age | repository created 2025-11-05; about 2,080 commits |
| Reach | 87 stars, 8 forks |
| Not there | language servers, Git, debugger, terminal (on its roadmap), plugins |
| License | Apache-2.0 |

## Assessment

Vix does far more. What Fulgur does better is narrower and matters more: it
treats every way of losing a file's contents as a case to handle. A save is
refused when the file changed underneath it, the editor records its own writes
so it does not report them as someone else's, a session database has one owner,
restored unsaved text is checked against the file it came from, and a CSV table
keeps the file's own dialect.

Vix is as strong or stronger on the local write itself (atomic replace,
symlinks, hard links, ownership), on encodings, on large files, and on the supply chain. Its
gaps are around the write: **when** it happens, and **what** was read.

**Update, 2026-12-27:** the eleven faults are fixed (T1118–T1128); the features
are not started. The table below describes Vix before the fixes.

**Advice: fix the faults before taking any feature.** The first six in the table
below can lose or change text without the person asking.

## Faults in Vix that the comparison exposed

Ranked by what can be lost.

| # | Fault | How known | What Fulgur does | Task |
| --- | --- | --- | --- | --- |
| 1 | A local save overwrites a file that changed on disk. With interval auto-save and unsaved edits, a `git checkout` is undone within seconds with no key pressed. The check exists but is on only for remote workspaces | read | Refuses the write and asks ([write.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/files/file_operations/save_ops/save_local/write.rs)) | T1118, done |
| 2 | Vix does not record its own save, so the next poll can report it as an outside change; a deleted file is ignored and its tab stays clean | read | Records the state it wrote ([suppression.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/files/file_watcher/suppression.rs)) | T1119, done |
| 3 | The table editor rewrites what it did not edit: `-5` is saved as `'-5`, CRLF becomes LF, a semicolon file gains a stray comma, needless quotes are dropped | tested | Keeps delimiter, byte order mark, line ending and quoting ([dialect.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/files/csv_support/dialect.rs)) | T1120, done |
| 4 | A remote shell save runs `cat > temp` then `mv` with no length check, so a connection dropped mid-upload can install a short file | read; no dropped link was tried | Renames only after the whole write succeeds over SFTP | T1121, done |
| 5 | Two running Vix instances share one hot-exit backup per file, so one can delete the other's; a backup does not say which version of the file it came from, so recovering after a `git pull` and saving reverts the pull | read | Locks its session database ([session_lock.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/state/db/session_lock.rs)) and checks restored edits against the file ([recovery_check.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/state/operations/recovery_check.rs)) | T1122, done |
| 6 | Enter in a CRLF file inserts a bare LF, and the status bar reads only the first line | tested | Knows LF, CRLF and Mixed ([line_ending.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/files/line_ending.rs)) | T1123, done |
| 7 | Ctrl+D cannot reach some matches: with three and the cursor on the last, the middle one is never selected. It and Select All Occurrences also match inside words, so `id` selects part of `width` | tested | Matches whole words when the selection is a word | T1124, done |
| 8 | A remote shell save makes the saver the file's owner and splits hard links | read | Restores ownership or writes in place ([sftp/write](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/sync/ssh/sftp/write)) | T1125, done |
| 9 | Settings and session files are truncated, then written (`confy` 2.0.0), so a crash or full disk can empty them | read | | T1126, done |
| 10 | On Windows, following a `file://host/share` link from a language server opens a network path, which can send the user's NTLM credentials | read; not tried on Windows | Refuses network shares ([markdown_links.rs](https://github.com/fulgur-app/Fulgur/blob/415189d830055459f3691366a16d11dd7fa9047d/src/fulgur/content_area/markdown_links.rs)) | T1127, done |
| 11 | Editing the active theme file and choosing Reload Settings changes nothing, because the name did not change | read | Reloads themes when the folder changes | T1128, done |

Fault 1 is a documented choice, not an oversight: the editor spec, the threat
model and the FAQ all describe the check as remote-only, and the FAQ says "save
to keep yours". That was reasonable for a save a person asks for after reading a
warning. It is not for auto-save, and the warning is one line in Messages. The
advice is to change it.

## Features worth taking

| Feature | Vix today | Value | Task |
| --- | --- | --- | --- |
| Remote saves off the interface thread, with a time limit | Synchronous; no `ServerAliveInterval`, so a stalled link freezes the screen | High | T1129 |
| Follow a log as it grows | The large-file spec lists `tail -f` as not done | High | T1130 |
| Move a tab | Close, next and previous only | Medium | T1131 |
| Color swatches without a language server | From the server only | Medium | T1132 |
| Bold, italic, heading and list toggles on a selection | Snippets and bracket surround | Medium | T1133 |
| Drop a file on a window; macOS "Open With" | Neither; the second is a known limitation | Medium | T1134 |
| A guard for unused translation keys and untranslated draw text | Missing keys and placeholders are checked; status and message literals only | Low | T1135 |
| Pin a chat peer's device key on first sight | Matrix calls a never-verified identity "verified" (by its spec) | Maintainer decision | T1136 |

## What Vix already has or does better

- Atomic writes that keep symlinks, hard links and ownership, with a recovery
  copy before an in-place write.
- Encodings, byte order marks, reopen or save with an encoding, a large-file
  viewer, read-only, hot exit, reload of unchanged buffers.
- SSH through the system `ssh`, so host keys, agents and `ssh_config` work
  as the person set them.
- Secrets in the OS keyring only, post-quantum TLS with `ring` banned, a
  Markdown preview that loads nothing from the network.
- Pinned CI actions, a checksummed `cargo-deny`, build attestations.
- `VIX_PROFILE` in place of an on-screen frame counter.

## What Vix should not copy

- **A session database.** One backup file per buffer is simpler; it only lacks
  an owner and a base version (T1122).
- **A background save queue for local files.** It exists to order asynchronous
  writes that Vix's synchronous save does not have. Remote saves (T1129) are the
  exception.
- **Turning CRLF into LF inside the buffer.** Vix keeps the file's bytes; make
  inserted line breaks match instead (T1123).
- **An operating-system file watcher.** Polling also works on remote hosts.
  Fix what the poll remembers first (T1119).
- **Its own SSH stack** (libssh2, its own `known_hosts` and `ssh_config`
  reading).
- **A sync server with age-encrypted sharing.** A new protocol and service to
  maintain, beside Cowork and instant messaging.
- **A portable mode that stores secrets unencrypted.** Portable mode itself is
  not planned here.
- **Lints allowed for the whole crate**, macOS and Windows tests that run daily
  or on request, a release step that downloads a tool without a checksum, and
  bundled themes copied to the user's folder once and never updated.

## Limits of this study

Nothing in Fulgur was built or run, so its behavior is as its code and
documents describe it. It was read by area (files; remote and security;
product and release), not line by line. Fulgur's sync server, Fulgurant, was not
studied.
