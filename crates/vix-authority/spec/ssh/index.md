# SSH authority

`SshAuthority` (T712): the workspace on another machine, reached with the
system `ssh` and plain POSIX `sh` + coreutils on the remote side. Phase 1 of
[`spec/remote-editing`](../../../../spec/remote-editing/index.md), TRAMP-style:
nothing is installed remotely.

**Status:** Shipped 2026-10-30 behind the crate's `ssh` feature (on in the
root `tasks` feature). Experimental user surface: `vix ssh://…` on the
command line ([`docs/remote-editing`](../../../../docs/remote-editing/index.md)).

Since T718, `SshAuthority` is `ShellAuthority<SshTransport>`: everything
below except *Connection* and the `ssh` command lines is the generic shell
authority, which `ContainerAuthority` ([`spec/container`](../container/index.md))
runs through `docker exec`, `podman exec`, `kubectl exec` or `wsl.exe`
instead. The public API is unchanged.

## Remote names (`ssh::SshTarget`, always built)

- `ssh://[user@]host[:port][/path]`: the user and path are `%`-decoded; an
  IPv6 host is bracketed (`ssh://[::1]:22/x`); `/~` and `/~/…` name the
  remote home; no path means the home.
- `/ssh:[user@]host[#port]:[path]` (TRAMP's form): the path is literal; an
  empty path means the home.
- Parsed into `SshTarget { user, host, port, path }`. Refused with a
  `TargetError`: an option-shaped host or user (`-…`), whitespace or control
  characters, `/` or `@` in a host, `:` in a user, a port outside 1–65535
  (digits only), a relative path, a NUL, or a bad `%` escape. `to_url()` gives
  the canonical `ssh://` form and round-trips.

## Quoting (`ssh::quote`, always built)

- `sh_quote(bytes)` single-quotes one word (`'` → `'\''`). Every remote path,
  argument and environment value goes through it as bytes, so any name
  without a NUL (spaces, quotes, `$`, newlines, invalid UTF-8) arrives intact.
  `quote_path` turns a leading `~` into `"$HOME"`.
- `envelope(script)` makes the remote command line. `sshd` hands it to the
  user's *login* shell, which may be `fish` or `csh`, where `'\''` and `!` mean
  something else. So the script travels as one word of octal digits after a
  fixed decoder: `exec /bin/sh -c '<decoder>' vix <digits>`. The decoder has no
  `\\`, `\'`, `!` or newline in it (tested), and turns the digits back into the
  script with `sed`, `tr` and `printf %b`, then `eval`s it in `/bin/sh`.
  Property tests run arbitrary bytes through both layers; a test runs the same
  write and read under every login shell installed (`sh`, `dash`, `bash`,
  `zsh`, `fish`, `tcsh`, `csh`).

## Connection

- `ssh -T -o BatchMode=yes -o ConnectTimeout=15 -o ControlMaster=auto
  -o ControlPath=<dir>/%C -o ControlPersist=600 [-p PORT] [-l USER] -- HOST
  <envelope>`. Nothing else overrides `ssh_config`, so host aliases, `User`,
  `Port`, `ProxyJump`, keys, the agent and host-key checking apply. No
  password or secret is ever on argv; authentication is `ssh`'s own (keys,
  agent, `SSH_ASKPASS`). `BatchMode` means a background operation fails
  rather than prompting under the UI.
- `connect(interactive)` opens the shared connection and probes the remote
  `stat`. Interactive, `ssh` may prompt on the terminal (BatchMode off), so it
  is called before the UI starts. `disconnect()` runs `ssh -O exit`; dropping
  the authority does not, so a second Vix on the same host keeps the
  connection until `ControlPersist` expires.
- Control sockets live in `$XDG_RUNTIME_DIR/vix-ssh`, else
  `/tmp/vix-ssh-<uid>` (the uid read from a private temp file's owner; no
  `unsafe`). The directory is created 0700; an existing one must be a real
  directory (not a link), owned by this user, with no group or other bits,
  or the authority refuses to start (`PermissionDenied`). A directory path too
  long for a 104-byte socket path, or holding whitespace or quotes, turns
  sharing off (`multiplexed()` reports it). `SshOptions` sets the program
  (an explicit path in tests), sharing, the directory, `ControlPersist`,
  `BatchMode` and `ConnectTimeout`. Windows' OpenSSH has no multiplexing.

## Operations

One short `sh` script per operation; the script's exit status names the error
kind (100 `NotFound`, 101 `PermissionDenied`, 102 `AlreadyExists`, 103
`IsADirectory`, 104 `NotADirectory`, 105 `DirectoryNotEmpty`, 106 conflict,
107/109 `TextReadError::NotRegular`/`TooLarge`, 108 `Unsupported`, 113 to
116 the `RemoteSaveError`s `Incomplete`, `NoRecoveryCopy`, `PutBack` and
`CopyKept`), and `ssh`'s
own 255 is `NotConnected` with its message. Other failures carry the remote's
error output.

| Operation | Remote side |
| --- | --- |
| `read`, `read_limited` | `cat`, `head -c N` |
| `read_text_guarded` | regular-file and size checks (`wc -c`) remotely, then `head -c max+1`; decoded locally with `vix_fileops::decode_text` |
| `write` | delegates to `write_atomic` so a dropped upload never shortens or truncates the remote file (T1137) |
| `write_atomic` | follow symlinks (`readlink`, at most 40), refusing (permission denied) a link on the path or any ancestor that sits in a sticky, world-writable directory and is owned by neither this user nor the directory's owner (T857: the `fs.protected_symlinks` rule local saves apply, T832; owners from `ls -ldn`, `id -u` only when such a link is met), exclusive temp file (`set -C`, umask 077 when replacing) in the same directory, filled from stdin, its length compared (`wc -c`) with the number of bytes sent (T1121, [below](#a-cut-upload-t1121)), `chmod` to the old mode, `mv -f`; where a rename would change the file's hard links, owner or group, or without a writable directory, write in place after a recovery copy (T1125, [below](#hard-links-and-owners-t1125)) |
| `write_atomic_if_unchanged` | the same, after checking the target's length and modification time (whole seconds) in the same script |
| `metadata`, `symlink_metadata` | `stat -L`/`stat`: GNU/BusyBox `-c '%f %s %Y %W'` or BSD/macOS `-f '%p %z %m %B'`, picked by a one-time probe |
| `canonicalize` | follow links, then `cd -P` and `pwd -P` |
| `read_dir` | glob `* .[!.]* ..?*`, kind and followed-dir flag per entry, NUL-separated |
| `create_dir_all`, `remove_file`, `remove_path` | `mkdir -p`, `rm -f`, `rm -rf` (a link is removed, never followed) |
| `rename`, `move_path` | `mv -f`, refusing to move *into* an existing directory (`std::fs::rename` semantics: an empty target directory is replaced) |
| `copy_recursive` | a destination that is a symlink is removed first (T832: `cp` and `mkdir -p` would follow it), then `ln -s` for a link, `cp -RP src/. dst` for a tree, `cp -P` for a file; before a tree is copied into an existing directory, every symlink inside it (`find dst -type l`, which does not follow links) whose relative path the source tree also has is removed (T857), so `cp -R` replaces it instead of writing through it, and links the source has no entry for stay (the agent path, `vix_fileops::copy_recursive`, does the same) |
| `trash` | `gio trash` or `trash-put` if present, else `Unsupported` |
| `is_unwritable` | `[ -f ] && ! [ -w ]` |
| `walk_files` | `git ls-files -co --exclude-standard` (filtered to real files) when ignore files are honored and the root is a git work tree, else `find -mindepth 1 -maxdepth D … -prune -o -type f -print0`; read as a stream and cut off at the limit; depth, hidden and pruned names re-applied locally |
| `which` | `command -v`, accepting only an absolute, executable file; option-shaped names or names with `/` are refused |
| `command` | see below |

`write_text_in_file_encoding` reads with the guard and encodes with
`vix_fileops::encode_like`, then writes atomically.

`metadata_batch` (T717) is one script per 200 paths: `for p in …; do` a
`stat` line (`o…`), `n` for a missing path or `e` for a failed `stat`;
`done`. So the App's change poll is one `ssh` run, not one per open file.

**With the remote agent** (T717, [`spec/agent`](../agent/index.md)), when
`SshOptions::agent` is not `Off` and `connect()` found or uploaded a `vix`
of this exact version, every operation in this table except `command` goes
to the agent first, and falls back to the script above only when the agent
is gone or the request is too large for a frame.

### A cut upload (T1121)

A connection that drops while a save is being sent ends the script's input
early, and `cat` then succeeds. So the script is told how many bytes were
sent, and a temp file of any other length is removed and reported
(`RemoteSaveError::Incomplete`, kind `UnexpectedEof`; the App says it in the
user's language) with the target untouched. A missing or failing `wc` counts
as a wrong length. Tests:
`ssh_save::a_save_whose_upload_is_cut_short_leaves_the_target_unchanged` (a
fake `ssh` that closes the input early),
`ssh_save::a_save_of_nothing_and_of_a_large_file_pass_the_length_check` and,
through the App,
`authority_ssh::the_app_opens_edits_and_saves_through_an_ssh_authority`.

**The in-place branch cannot promise this.** A file that is written over
(below) is never written from the network: the upload is staged and its
length checked first, so a dropped connection leaves the file as it was. The
copy over the file is still not whole-or-nothing: a full disk, or a script
killed part-way, can leave it short, with its previous contents in the
recovery copy. Plain `write` delegates to `write_atomic` (T1137), so it
carries the same upload-length check and atomic install.

### Hard links and owners (T1125)

A rename replaces the file's inode. So, as the local writer does (T663), the
script renames only when the target has one hard link and the owner and group
(`ls -ldn`) a new file beside it gets; a new file, or a target that is not a
regular file, is simply renamed into place. Otherwise, and when the directory
cannot be written:

1. the upload is staged (beside the file, or in the recovery directory) and
   its length checked;
2. the target must be writable by the remote user, and open for appending
   (`: >>`, which writes nothing; this also catches Linux's
   `fs.protected_regular`), else permission denied;
3. it is copied to `${XDG_STATE_HOME:-$HOME/.local/state}/vix/recovery` on
   the remote machine (directory 0700, file 0600, name
   `vix-save-<pid>-<nanos>-<n>-<file name>.vixcopy`) and compared with
   `cmp`. Without an absolute `HOME` or `XDG_STATE_HOME`, or when the
   directory or copy cannot be made, the save is refused
   (`RemoteSaveError::NoRecoveryCopy`) and the file is untouched. A container
   user with no writable home is in this case;
4. the staged upload is copied over the file, keeping its inode, links, owner
   and mode. On success the copy is removed; on failure it is copied back
   (`PutBack`), and if that fails too it stays and the error names it
   (`CopyKept`).

A file the remote user can write but does not own is therefore written in
place; one they neither own nor may write is refused, where a rename in a
writable directory used to replace it. The remote recovery copy is a plain
copy, not the local writer's `*.vixrecover` record, so no Vix offers it at
start; after a failure that loses the connection too, look in that directory.
ACLs and extended attributes are still lost by a rename. The scripts need
`ls`, `awk`, `wc` and `cmp` besides the commands above.

Tests, in `crates/vix-authority/tests/ssh_save.rs` (a fake remote `ls`
plays the other owner):
`ssh_save::a_save_keeps_a_second_hard_link`,
`ssh_save::a_save_of_a_file_the_saver_does_not_own_writes_it_in_place`,
`ssh_save::a_save_keeps_a_group_other_than_the_new_files`,
`ssh_save::a_file_the_saver_neither_owns_nor_may_write_is_left_alone`,
`ssh_save::a_cut_upload_never_reaches_a_file_written_in_place`,
`ssh_save::a_failed_in_place_write_puts_the_file_back`,
`ssh_save::a_file_that_cannot_be_put_back_is_kept_in_the_recovery_copy` and
`ssh_save::without_a_place_for_the_copy_nothing_is_written_in_place`.

Untested: the `fs.protected_regular` refusal (Linux only; it needs two users).

### Processes

`command(spec)` returns a `Command` running `ssh … HOST <envelope>` whose
script is: `cd -P -- <cwd> || exit 1` (T715: `-P` resolves `..` physically, as a local `chdir` does), then `KEY=<value>; export KEY` or
`unset KEY` for each environment change in order, then `exec <program>
<args…>`, every word quoted. An option-shaped program or an invalid variable
name is refused (`InvalidInput`). `Arg::Raw` is an ordinary argument (the
remote is POSIX). The caller configures stdio and spawns as before; anything
it sets on the `Command` itself (environment, working directory, process
group) applies to the local `ssh`, not the remote program, so call sites put
those in the spec. Stopping the local `ssh` closes the channel; a remote
program that ignores its closed stdin/stdout may keep running (T717).

Language servers and debug adapters (T716) go through `command` like any
other process. Their stdio is the `ssh` channel, so the framed protocol needs
no proxy; the App looks each one up first with `vix_authority::can_run`
(one `command -v` round trip) and starts it in the workspace root. Their
paths are the remote's own, so a `file://` URI built from an authority path
is already the URI the remote server expects.

### The terminal (T716)

`terminal(_, cwd)` returns `ssh -t -o BatchMode=… -o ConnectTimeout=… -o
ControlMaster=auto -o ControlPath=… -o ControlPersist=… [-p] [-l] -- HOST
<envelope>`: the same options and shared connection as every operation,
with `-t` (a remote pseudo-terminal) in place of `-T`. The script is `cd -P
-- <cwd>` (left out when `cwd` is `None`; a failing `cd` leaves the shell in
the home directory with `cd`'s own message) then `exec "${SHELL:-/bin/sh}"
-l`, the remote user's login shell. The local shell name is not used, and
the spec sets no local working directory. The App runs it on a local PTY;
`TERM` travels with `ssh` as usual. Closing the terminal kills the local
`ssh`, which closes the remote session (the remote shell gets a hangup).

### BusyBox and musl hosts (T801)

The scripts use only what Alpine's BusyBox provides, and the container
conformance run covers them as root. T801 swept the differences that run
cannot see, on Alpine 3.24 (BusyBox, musl) as an unprivileged user and over
a real `sshd` whose login shell is BusyBox `ash`:

| Command | BusyBox behavior | What the scripts do |
| --- | --- | --- |
| `stat -c '%f %s %Y %W'`, `stat -L` | `%W` prints a literal `W`, not `0` or `?` | the parser reads any non-number as "no birth time" (unit test) |
| `find` | `-mindepth`, `-maxdepth`, `-prune`, `-print0` and `-exec … {} +` are build options, all on in Alpine | used as is; a BusyBox built without them fails the walk with an error, never a wrong list |
| `sed` | no GNU extensions | only `s/…/X0&/g` in the quoting decoder |
| `readlink`, `dirname` | take `--`; no `-f` needed | links are followed by the scripts' own loop |
| `mktemp` | no `--suffix`, different `-p` | not used: temporary names are exclusive creates (`set -C`) next to the target |
| `[ -O ]`, `set -C`, `umask`, `printf %b`, `xargs -0`, `cp -RP`, `sha256sum` | as POSIX and GNU | used as is |
| login shell `ash` | POSIX `sh` | the envelope (above) is plain POSIX, so any POSIX login shell runs it |
| `ls -ldn`, `awk`, `wc -c`, `cmp -s` | all present | a save's owner, length and copy checks (T1121, T1125) |
| `gio`, `trash-put` | absent | `trash` is `Unsupported`, as on any host without them |

The agent's find step learns the C library the same way on every Linux
host (`/etc/alpine-release`, `/lib/ld-musl-*`, `ldd --version`, `getconf
GNU_LIBC_VERSION`; see [`spec/agent`](../agent/index.md#which-binary-is-sent-t801)).
`scripts/test-ssh-alpine` (and the GitHub-only `alpine-sshd` job of
`.github/workflows/ssh.yml`) runs the conformance suite over a real Alpine
`sshd`, first through the scripts and then through the uploaded static agent.

## T710 leftovers decided here

- **`no_tty_prompts`** (`tui/src/app.rs`) now adds its environment
  (`GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never`, `GIT_SSH_COMMAND`) to the
  `ProcessSpec`, so it reaches the remote side; the process group
  (`detach_from_tty`) still goes on the local `Command`. There is no remote
  terminal to prompt on (`ssh -T`).
- **`vix-git`'s cached `git` path** is used only under the local authority;
  any other authority runs the bare `git`, which its own side resolves on its
  `PATH` (a POSIX `exec` never searches the working directory).
- **The AI `cli` provider** always runs on this machine through
  `LocalAuthority`: it is the user's own tool, signed in locally, and its
  prompt is a local private temp file. Under a remote authority it runs in the
  local temp directory instead of the (remote) workspace root.

## Testing

`crates/vix-authority/tests/ssh.rs` (Unix): a fake `ssh` script, named by
explicit path (no `PATH` editing), skips the options and host and runs the
remote command with a login shell's `-c`. Against it: `conformance::run`
passes; the exact argv (options, `-p`, `-l`, `--`, no script text in clear);
the control directory is 0700 and a shared or linked one is refused; a
`ProcessSpec` with a quoted `cwd`, hostile arguments and environment values
round-trips, and `env_remove` removes a variable the local process had;
saves write through links, keep the mode, refuse a stale version and leave
no temp files; error kinds; odd names (newline, quote, `$`, `*`, leading
`-`, non-ASCII) list, read and walk; every installed login shell, and the decoder under every installed `/bin/sh` candidate (`dash`, `bash`, `ksh`, `mksh`); property
tests for both quoting layers. `a_real_host_conforms` runs the suite (and, T716,
`can_run` and the terminal's script without a PTY) against
the host in `VIX_TEST_SSH_HOST` (`user@host` or a remote name) and does
nothing without it. [`scripts/test-ssh-local`](../../../../scripts/test-ssh-local) (T719) runs
it against a throwaway non-root `sshd` on `127.0.0.1` with generated keys, its own
`ssh_config` and `known_hosts` (host-key checking on) and an `ssh` wrapper on `PATH` that
adds `-F`, never touching `~/.ssh`; `.github/workflows/ssh.yml` runs that script on
`ubuntu-latest` when this crate changes, or on demand (GitHub only; see
[`spec/ci`](../../../../spec/ci/index.md)). `tui/tests/authority_ssh.rs`
installs an `SshAuthority` over the fake `ssh` and drives the App's open and
save; `tui/tests/authority_remote_tools.rs` (T716) drives a language server,
a debug adapter, a run configuration and the terminal over it, and
`the_terminal_is_a_login_shell_over_ssh_t_in_the_workspace` checks the
terminal's argv and runs its script. Unit tests cover the URL forms, both `stat` flavors' replies and the
walk filters.

## Host keys and secrets (T714)

Vix passes no host-key option (`StrictHostKeyChecking`,
`UserKnownHostsFile`, `GlobalKnownHostsFile`) and no authentication option,
so `ssh_config` and `known_hosts` decide, and every command after the
interactive first connect of `vix ssh://…` runs with `BatchMode=yes`: an
unknown or changed host key, or a key that needs a passphrase, fails instead
of being accepted or asked for under the UI. **File → Open Remote…** connects
with `BatchMode=yes` too, and its error says to run `ssh host` once (or
`ssh-add`) or to start with `vix ssh://…`. Vix never writes `known_hosts`.
Nothing secret is ever on argv: `SshAuthority` builds argv only from the
target (user, host, port) and its `SshOptions`, never from settings;
`tui/tests/remote_ui.rs` checks every argv of a session against
password-like values planted in the settings.

## Not done (later tasks)

- ~~The App's save does not call `write_atomic_if_unchanged`~~ — T713 wires
  it for a remote workspace, with a per-tab disk stamp and an overwrite /
  compare / cancel prompt.
- ~~Connection-lost state, reconnect, status-bar host, the Open Remote
  dialog; trust prompt~~ — T713, T714 (see
  [`spec/remote-editing`](../../../../spec/remote-editing/index.md)).
- Per-path routing (a local file opened while a remote workspace is
  installed still goes to the remote). ~~Remote search with `rg`~~ (T715);
  ~~remote LSP/DAP path mapping and a remote terminal~~ (T716).
- ~~Batching: the external-change poll stats each open file over its own round
  trip (T717's agent).~~ Done (T717): `metadata_batch`, one script (or one
  agent batch) per poll.
- The remote `PATH` is that of a non-interactive `sh` (profile files are not
  read). The git-based walk applies git's ignore rules only (not `.ignore`
  files); the `find` walk outside a work tree applies none.
- Modification times are whole seconds. A save keeps hard links, owner and
  group (T1125); ACLs and extended attributes are not carried over by the
  rename (as locally).
