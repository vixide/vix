# Integrated Terminal

Integrated terminal: a real PTY hosting a shell, parsed by `vt100`.
**Tools → Terminal → Show/Hide Terminal** (action `tools.terminal`) opens a real
interactive shell on a pseudo-terminal inside Vix, or shows and hides the
terminals already open. Several terminals can be open at once, as tabs (T631).

## Behavior

- A PTY is created with `portable-pty` (Unix `openpty` / Windows ConPTY) and the
  user's shell (`$SHELL`, else `/bin/sh`; `cmd.exe` on Windows) is spawned in the
  workspace root with `TERM=xterm-256color`, and with `VIX_FORWARD_SOCKET`,
  `EDITOR` and `GIT_EDITOR` as [below](#opening-files-in-this-vix-t1048)
  (`Terminal::open_command_env`).
- **A failed PTY open is tried again (T885).** On a loaded Mac, `openpty`
  sometimes fails while other processes open PTYs, with "Unknown error: -6"
  (the kernel's internal `EREDRIVEOPEN`, which should never reach a program),
  and the next open succeeds; a PTY table that is really full
  (`kern.tty.ptmx_max`) can free a slot as other terminals close. Opening a
  terminal (and restarting one) tries up to `OPENPTY_TRIES` (5) times, pausing
  `OPENPTY_PAUSE` (25 ms), then 50, 100 and 200 ms, between tries; only the
  PTY open is retried, never the spawn of the program. After the last try the
  error reads "could not open a pseudo-terminal (tried 5 times): …" with the
  last cause.
- A reader thread feeds the shell's output into a shared `vt100::Parser`, which
  maintains the screen grid and a bounded scrollback; the UI renders the grid each
  frame (cell colors, bold/italic/underline/inverse, and the cursor).
- **Nothing the child writes is lost, and its exit is reported after its last
  output (T884).** Vix keeps its own copy of the PTY slave open until the child
  has exited; an exit watcher thread checks every `EXIT_POLL` (50 ms), reaps
  the child, and only then closes that copy, so the reader reads to EOF and
  `Terminal::alive` turns false after the last byte has reached the parser.
  Closing it at spawn, as Vix did before, made the child's exit the last close
  of the slave, and on macOS a line a short-lived child (`printenv`, `echo`, a
  failing `ssh`, an OC `exec`) wrote just before it exited was then lost when
  the reader had not read it yet: about 3 children in 100 under load. Every
  terminal tab, the OC menu's container shell and a remote workspace's `ssh -t`
  session open through `Terminal::open_command`, so all of them get this.
  Killing (on close and restart) checks and reaps under the same lock the
  watcher reaps under, so a child already reaped is never signalled.
- While shown, the terminal **captures all key input** and forwards it to the
  active shell (`terminal::encode_key` maps crossterm events to byte sequences:
  control combos, Alt-as-meta, arrows, function keys, etc.), except its own
  chords:
  - `Ctrl+]` hides the overlay. Hidden terminals keep running; `tools.terminal`
    shows them again.
  - `Shift+PgUp` / `Shift+PgDn` page the scrollback (a page is the screen height
    less one line); `Shift+Home` jumps to its top and `Shift+End` back to the live
    screen.
  - `Ctrl+PgUp` / `Ctrl+PgDn` switch to the previous / next terminal.
  - `Ctrl+Up` / `Ctrl+Down` go to the previous / next command the shell
    marked ([below](#shell-integration-t1038)), as in VS Code's terminal.

  Any other key first returns the view to the live screen, then goes to the
  shell.
- The PTY is resized to match the overlay each frame so the shell wraps correctly.
- When a shell exits, `poll_terminal` reports it once (`status.terminal_exited`)
  and the tab **stays**, marked `exited` in the title, with its transcript. Enter
  restarts the shell in place; any other key closes the tab
  (`status.terminal_closed`); the overlay goes with the last tab (T666).
- Opened before the first frame has been drawn (no editor area yet), the PTY
  starts at 24 x 80 rather than 1 x 1; the first frame resizes it.
- `Terminal::send_bytes` writes already-encoded input. Its callers are Cowork's
  shared terminal (T697, `spec/cowork`: keystrokes from a guest the host allowed
  to type) and mouse forwarding (below). The PTY itself never leaves this
  machine; only its rendered screen is shared.

## Multiple terminals (T631)

`App::terminals` is a `vix_terminal::Tabs<Terminal>`: an ordered set of tabs,
one active, each with a stable id that is never reused, plus whether the overlay
is shown. The pure bookkeeping (`push`, `next`/`prev`/`select`, `remove`,
`close_active`, `retain`) is generic and unit-tested without a PTY.

The **Tools → Terminal** submenu:

| Item | Action | Does |
|------|--------|------|
| Show/Hide Terminal | `tools.terminal` | Shows the overlay, opening a first terminal if none is open; hides it when shown. |
| New Terminal | `terminal.new` | Opens another terminal as a new tab, makes it active and shows the overlay. |
| Next Terminal / Previous Terminal | `terminal.next` / `terminal.prev` | Activates the next / previous tab (wrapping) and shows the overlay. |
| Copy Terminal Text | `terminal.copy` | Copies the active terminal's selection, or its whole visible view, to the clipboard. |
| Send Selection to Terminal | `terminal.send_selection` | Sends the editor's selection, else its current line, to the active terminal as a command and presses Enter (T666). |
| Restart Terminal | `terminal.restart` | Runs the active terminal's command again on a fresh PTY in place (T666). |
| Toggle Terminal Key Capture | `terminal.toggle_capture` | Chooses whether Ctrl/Alt chords reach the shell or the editor (T666). |
| Previous Command / Next Command | `terminal.prev_command` / `terminal.next_command` | Scrolls the active terminal to the previous / next command the shell marked; `Ctrl+Up` / `Ctrl+Down` (T1038). |
| Select Command Output | `terminal.select_output` | Selects the output of the command gone to last, else of the last command (T1038). |
| Copy Command Output | `terminal.copy_output` | Copies the whole output of the command gone to last, else of the last command (T1038). |
| Close Terminal | `terminal.close` | Stops the active terminal's shell and removes its tab; the next tab becomes active. |

With no terminal open, the items after Send Selection to Terminal say so (`status.terminal_none`). With more
than one terminal, the overlay's first row is a tab strip (`1`, `2`, …), the active
tab highlighted. The overlay stays where the terminal has always been drawn (over
the editor area) rather than moving into the bottom dock: the dock is a line
buffer with its own focus, scrolling and click handling, and a terminal there would
need a second key-capture path.

The OC menu's container shell (`oc.shell`) opens as a new tab beside any shells
already open.

## Scrollback (T631)

Each terminal's parser keeps the last `terminal_scrollback` lines (a setting;
default `DEFAULT_SCROLLBACK` = 2000, clamped to `MAX_SCROLLBACK` = 50 000, 0 for
none), read when the terminal opens. A `vt100` cell is about 36 bytes, so the
default at 120 columns is roughly 9 MB per terminal, and the cap bounds the worst
case. While scrolled back the title says how far (`ui.terminal_scrolled`) and the
caret is hidden; output that arrives meanwhile keeps the view on the same lines.
The full-screen (alternate) screen has no scrollback.

`Terminal::scroll_by`, `scroll_to_bottom` and `scroll_offset` are the API; the
pure half, `scroll_parser`, works on a bare `vt100::Parser` and is what the unit
tests drive. `vt100` 0.16 is required: 0.15 panicked (or, in release builds,
showed the wrong rows) when the view was scrolled back further than the screen is
tall.

## Mouse: selection, copy and forwarding (T631)

The renderer records the terminal's screen rectangle (`Layout::terminal`).

- When the child has asked for mouse reports (`vt100`'s mouse protocol mode is
  not `None`), clicks, releases, drags (in the motion modes), motion (any-motion
  mode) and the wheel over the screen go to it, encoded by `encode_mouse` in the
  encoding it chose: SGR (`ESC [ < b ; x ; y M/m`), UTF-8, or the legacy bytes,
  with Shift/Alt/Ctrl added to the button code. Holding Shift selects in Vix
  instead, as in xterm.
- Otherwise the wheel scrolls the scrollback three lines a notch, and a left drag
  selects text (reading order, end cell included; shown in reverse video). When
  the button comes up over a non-empty selection it is copied, through the open
  buffer's fallback-aware copy when there is one (else `vix-clipboard`), and the
  status says so (`status.terminal_copied`). The selection is in view
  coordinates, so scrolling, resizing and typing clear it.

## Terminal-to-editor bridge (T666)

- **Working directory (OSC 7).** The reader thread watches the shell's output for
  `ESC ] 7 ; file://host/path` (ended by BEL or `ESC \`), across read-chunk
  boundaries (`Osc7Scanner`, pure and unit tested; the host part is ignored,
  `%XX` is decoded, `file:///C:/x` becomes `C:/x`). `Terminal::cwd` is the last
  directory announced, else the directory the terminal started in. Shells
  announce it with a prompt hook (zsh/bash/fish integration, or
  `printf '\033]7;file://localhost%s\007' "$PWD"`); without one, paths resolve
  against the starting directory and then the workspace root.
- **Open from output.** Ctrl+click on terminal output (the view, so scrollback
  too) opens a location and hides the overlay. The clicked word is read as
  `path[:line[:col]]` (`word_in`, quotes/brackets/trailing punctuation trimmed);
  if that file exists (against the terminal's directory, then the workspace
  root) it opens there. Otherwise the whole row goes through the same problem-matcher
  parser as the task dock (`vix_tasks::matcher::locate`, T632 - one parser, via
  `App::output_location`, shared with `dock_line_location`), which finds rustc
  arrows, Python frames, gcc/tsc/eslint/go lines and so on. Nothing found: the
  click does nothing. When the child asked for the mouse, Ctrl+click still opens a
  location if there is one under the pointer, else goes to the child.
- **Send to Terminal.** `Terminal::send_text` wraps the text in bracketed-paste
  markers when the shell asked for them (`paste_bytes`), else sends newlines as
  carriage returns, then Enter. Every control character but tab, LF and CR is
  dropped first: the text usually comes from a file, and an `ESC [ 201 ~` in it
  would end the paste early, so that the shell ran the rest (T1191). With no
  terminal open one is opened; with no buffer or only blank text,
  `status.terminal_nothing_to_send`.
- **Restart in place.** `Terminal::restart` starts the saved command (program,
  arguments and directory) on a new PTY **sharing the same parser**, so screen
  and scrollback are kept; it first leaves the alternate screen (only if the old
  shell was on it) and mouse modes, and writes a separator line
  (`ui.terminal_restarted`). It works on a live terminal too (the old child is
  killed once the new one has spawned), and the OSC 7 directory resets.
- **Key capture.** `Ctrl+\` or `terminal.toggle_capture` flips a per-terminal flag
  (default on). With capture off, keys carrying Ctrl or Alt (other than the
  overlay's own chords: `Ctrl+]`, `Ctrl+\`, `Ctrl+PgUp`/`Ctrl+PgDn`) are
  not forwarded; `terminal_key` returns `false` and they fall through to the
  editor's normal handling while the overlay stays open. Plain and Shift keys
  still go to the shell. The title says `editor keys` while it is off.

## Shell integration (T1038)

The shell marks where each prompt starts, where a command's output starts
and how the command ended, with the OSC 133 sequences every terminal that
does this reads (iTerm2, VS Code, Ghostty, WezTerm; FinalTerm's): `ESC ] 133
; A` (prompt), `B` (command line), `C` (output) and `D ; <exit code>`
(ended), each ended by BEL or `ESC \`; parameters after the letter (fish's
`A;click_events=1`) are ignored. Vix reads them from any program, so a
shell with its own integration (fish 4, a user's iTerm2 or VS Code script)
works as well as Vix's.

- **Reading the marks** (`ShellMarks`, `marks.rs`). The reader thread
  passes each chunk through `ShellMarks::process`, which scans for marks
  across chunk boundaries and feeds the parser in pieces that end at each
  mark, so a mark lands where the cursor is when the parser reaches it.
  Places are absolute lines, counted from the first line the terminal
  printed: `vt100` does not report lines scrolled off the screen, so each
  piece (at most `PIECE`, 256 bytes, and one byte fewer than the scrollback
  holds) is parsed with the view one line back and the count read from how
  far `vt100` moved it. A screen switch (`ESC [ ? … h/l`) and an erase in
  display are parsed on their own; resizing goes through
  `ShellMarks::resize`, which counts the rows a resize pushes into or pulls
  from the scrollback; the user's own scrolled-back view stays on its lines.
  Marks are kept on the normal screen only, and only with a scrollback of at
  least `MIN_SCROLLBACK` (2) lines. Erasing below the cursor takes the
  marks below it, erasing the screen (`clear`) those on it, and `ESC c`
  all of them; a command whose prompt has left the scrollback is forgotten,
  and at most `MAX_COMMANDS` (1000) are kept. A prompt drawn again on its
  line (a theme redrawing it) is one prompt; a new prompt ends a command
  that had no `D`. A restart forgets the old shell's commands.
- **A command** (`Command`) is its prompt line, where its output started and
  ended, and its exit code. Its status (`CommandStatus`): running (output
  started, not ended), succeeded (exit 0), failed (another code) or
  finished (ended with no code); a prompt whose command never ran (the live
  prompt, Enter on an empty line) has none. Its output is the lines from
  `C` to `D`, an end at column 0 ending the line before; a running
  command's output runs to the cursor. `lines_text` reads lines from the
  scrollback and the screen alike, a wrapped row joined to the next.
- **The marks beside the prompts.** Each prompt shown whose command ran gets
  a mark on the overlay frame's left edge, beside its row: `✓` succeeded,
  `✗` failed, `●` running, `·` finished without a code, in the theme's
  added, error, info and dim colors (`Terminal::command_marks`). Nothing
  moves the screen, so the shell's width is unchanged.
- **Going to a command.** `terminal.prev_command` and
  `terminal.next_command` (`Ctrl+Up` / `Ctrl+Down`, `Terminal::jump_command`)
  scroll the view so the command's prompt is the top row (or show the live
  screen when it is on it), going from the command gone to last, else from
  the live prompt; past the last, the view returns to the live screen.
  Scrolling or typing forgets the command gone to. With no marks the status
  says so (`status.terminal_no_commands`).
- **Its output.** `terminal.select_output` (`Terminal::select_output`)
  scrolls to the prompt of the command gone to last, else of the last
  command that ran, and selects its output as far as the view shows it (the
  selection is in view coordinates); `terminal.copy_output`
  (`Terminal::copy_output`) copies all of it, scrollback included, through
  the same clipboard path as Copy Terminal Text. Nothing to select or copy:
  `status.terminal_no_output`.
- **Vix's integration** (`integration.rs`, the scripts in `src/shell/`).
  When a local terminal opens and the `terminal_shell_integration` setting
  is on (the default), a program named `zsh`, `bash` or `fish` starts with
  Vix's scripts, written to `<state dir>/shell-integration` (owner-only,
  rewritten only when they changed, through a rename so a shell starting
  meanwhile never reads half a file). They are given the way each shell
  takes startup files, so the user's files are never edited and still run:
  - **zsh**: `ZDOTDIR` points at Vix's `.zshenv`, `.zprofile` and `.zshrc`,
    which each load the user's own (from the user's `ZDOTDIR`, passed on as
    `VIX_USER_ZDOTDIR`, else `HOME`, following a `ZDOTDIR` the user's
    `.zshenv` sets), give `ZDOTDIR` back after `.zshrc` (so `.zlogin` and
    a nested zsh read the user's files), then add the hooks.
  - **bash**: `--init-file` runs Vix's script in place of `~/.bashrc`; it
    sources `~/.bashrc` first. The output mark comes from `PS0` on bash 4.4
    and later, else from a `DEBUG` trap (macOS's bash 3.2), unless the user
    has one.
  - **fish**: `-C` sources Vix's script after the user's configuration; fish
    4 prints the marks itself, so the script adds them only for fish 3 and
    older. Fish 4 also queries the terminal and waits for the answers (see
    "Answering queries" below).

  Each also prints OSC 7 with the directory from the prompt hook, so
  Ctrl+click resolves against it. The `A` mark is put in the prompt itself
  (zsh, bash), after any theme rebuilt it, so it is drawn where the prompt
  is; the exit code is read first thing in the prompt hooks. Another
  program (`sh`, `ssh`, a container shell), a remote workspace's terminal
  and a terminal opened with the setting off get nothing. If the scripts
  cannot be written, Messages says so (`msg.terminal_integration_failed`)
  and the shell starts without them.

- **Answering queries** (`Queries`, `queries.rs`). `vt100` parses a
  query and answers nothing, and fish 4 waits for one: at startup it sends
  the kitty keyboard query, `XTVERSION`, OSC 11 (background color) and
  `XTGETTCAP`, then primary device attributes (DA1), and before each prompt a
  cursor position request (DSR 6) and DA1 again; it waits up to 10 seconds
  for the DA1 answer before it draws anything, then warns that it "could not
  read response to Primary Device Attribute query" and stops asking. So the
  reader thread answers three queries, found across chunk boundaries and
  answered in the order asked:
  - **DA1** (`ESC [ c`, `ESC [ 0 c`): `ESC [ ? 62 ; 22 c`
    (`DEVICE_ATTRIBUTES`), a VT220-class terminal with ANSI color, as
    Ghostty answers; it claims no sixel graphics or printer.
  - **DSR 5** (`ESC [ 5 n`, status): `ESC [ 0 n` (`STATUS_OK`).
  - **DSR 6** (`ESC [ 6 n`, cursor position): `ESC [ <row> ; <column> R`,
    counted from 1 on the screen shown (normal or alternate), where the
    cursor was when the query was parsed: the parser is fed in pieces that
    end at each query. Origin mode is not taken into account (`vt100` does
    not expose it).

  Everything else (DA2, DA3, `ESC [ ? 6 n`, `XTVERSION`, the kitty keyboard
  query, OSC 10/11, `XTGETTCAP`) goes unanswered, as from a terminal without
  those features: a DA1 answer that arrives first tells the program the
  queries before it went unanswered. The answers carry nothing from the
  program's output but the cursor's place. They are written to the PTY by a
  thread of their own, at most `REPLY_QUEUE` (64) answers waiting (more are
  dropped), so a program that floods queries and reads no input never stalls
  the reader. Every terminal answers, whatever runs in it and whether or not
  the integration is on.

Tests: recorded zsh 5.9, bash 5, bash 3.2 and fish 4.9 sessions (fish's own
marks; recorded in a terminal answering its queries, host and home
replaced) (`crates/vix-terminal/tests/fixtures/osc133/`) give the same commands, statuses and
output whether fed whole, byte by byte, or on a screen two rows tall that
scrolls them away; hand-made streams cover both terminators and fish's
parameters, a missing code, a redrawn prompt, erases and resets, the
alternate screen, the scrollback forgetting commands, a small scrollback,
the cap, a scrolled-back view and resizing (`crates/vix-terminal/src/marks/tests.rs`); going
to, selecting and copying commands on a PTY, and a real zsh, bash and fish
started with the integration, each skipped when not installed, fish drawing
its first prompt without the 10-second wait and its warning
(`crates/vix-terminal/src/commands.rs`); the queries fish sends, found whole
or split, sequences that only resemble them left alone, and each answered where the cursor was
(`crates/vix-terminal/src/queries.rs`); which shells get what and
the files written (`crates/vix-terminal/src/integration.rs`); the actions, keys and statuses
(`tui/tests/integration/terminals.rs`, `tui/src/app/terminal/tests.rs`)
and the marks drawn (`tui/src/ui/terminal.rs`).

## Remote workspaces (T716)

The PTY is always this machine's; what runs on it comes from the workspace
authority (`vix_authority::Authority::terminal`). Locally that is the shell
above, in the workspace root, unchanged. In an SSH workspace it is `ssh -t` over
the workspace's shared connection (`ControlMaster`), whose far end starts the
remote user's login shell (`$SHELL -l`, else `/bin/sh -l`) in the remote
workspace directory; the local `ssh` starts in Vix's own working directory.
In an untrusted remote workspace (T714) the remote shell starts in the remote
home directory instead, so nothing the workspace defines (a shell `cd` hook,
an `.envrc`) runs by itself, and the status line says so
(`status.remote_terminal_home`). Closing the terminal kills the local `ssh`,
which ends the remote shell. `Terminal::open_command` takes any `OsStr`
program and arguments. Every new terminal tab (T631) goes through the same
authority, so each is its own remote shell over the one shared connection.

## Cowork (T697, T631)

The shared terminal is the tab that was active when the host confirmed
**Share Terminal**, pinned by its id. Switching tabs on the host never changes
what guests see, guests' keystrokes (when allowed) go only to that tab, closing
another tab leaves the share alone, and closing the shared tab ends it. With more
than one terminal the shared tab is marked in the tab strip
(`ui.terminal_shared_tab`). What is shared is always the live screen
(`Terminal::live_screen`): the host scrolling back is not sent.

## Opening files in this Vix (T1048)

Typing `vix FILE` in a Vix terminal, or running `git commit` there, used to
start a second Vix inside the first. Now it opens the file in the Vix that
owns the terminal, as TTT's `TTT_FORWARD_SOCKET` does (ideas only,
`spec/lessons/ttt`).

- **The socket.** When a local terminal opens (and the `terminal_forward`
  setting is on, the default), the App makes one Unix domain socket for the
  whole process, `<dir>/<pid>.sock`, where `<dir>` is
  `$XDG_RUNTIME_DIR/vix` when that is set, else `<data dir>/run`. The
  directory is made mode 0700 (an existing one must belong to this user and is
  set back to 0700), the socket mode 0600; a stale socket left by an earlier
  process with the same id is replaced, and others are left alone (a client
  just finds nobody listening). The socket goes when the App is dropped.
  No network port is ever opened. If the socket cannot be made (a path too
  long for a socket, a directory of another user), Messages says so once
  (`msg.forward_unavailable`) and terminals open without it.
- **What the terminal gets.** `VIX_FORWARD_SOCKET` names the socket.
  `EDITOR` is set to `<this executable> --wait` unless the user's
  environment (Vix's own, or the workspace's activated one) sets `EDITOR` or
  `VISUAL`, and `GIT_EDITOR` likewise unless it sets `GIT_EDITOR`,
  `VISUAL` or `EDITOR`, or git (run in the workspace root, in a
  build with the `git` feature) has a `core.editor`: git's order is `GIT_EDITOR`, `core.editor`, `VISUAL`,
  `EDITOR`, so an editor the user chose still wins. `VISUAL` is never set. The path is single-quoted when it needs it
  (git runs the editor through `sh -c`). A remote workspace's terminal (its
  shell cannot reach this socket) and a terminal opened with the setting off
  (or with no socket) get only an empty `VIX_FORWARD_SOCKET`, so one inherited
  from an outer Vix is not passed on (the client treats empty as unset); an
  OC container shell gets nothing; terminals already open keep what
  they got (a restart keeps it too).
- **The protocol** (`vix_terminal::forward`, version 1) is one JSON object
  per line, each with `"v": 1` and a `"type"`. The client sends `open`
  (`files`: absolute `path` with optional 1-based `line` and `col`;
  `folders`: absolute paths; `wait`), and gets `ok` (`pid`, `root` of the
  receiving Vix) or `err` (`message`). With `wait` the connection stays
  open for `closed` (every forwarded tab has been closed) or `quit` (the
  editor is quitting first). A line is at most 64 KiB; an `open` names 1 to
  256 paths, all absolute and without NUL, with lines and columns from 1 (a
  column only with a line); another version, junk or a non-`open` request is
  answered with `err` by the socket's own thread and goes no further.
- **Receiving.** The accept thread checks the peer (below), reads one line
  (2 s at most) and hands the checked request, with its connection, to the
  App over a channel. `App::poll_forward`, called from `App::tick` on the
  main loop, opens each file through the normal open path (the cursor goes
  to its line and column), adds each folder as **Add Folder to Workspace**
  does, hides the terminal overlay and focuses the editor
  (`status.forward_opened`, or `status.forward_waiting` with `wait`), and
  replies. A waiting client is kept with the canonical paths of the tabs it
  opened; each tick ends the waits none of whose paths is open in a tab any
  more (`closed`). A wait whose files all failed to open ends at once. When
  the App is dropped every waiting client gets `quit`.
- **The client** (`vix`, `tui/src/forward_cli.rs`) forwards only when
  `VIX_FORWARD_SOCKET` is set, `--new-window` is not given, and the
  arguments are a plain open of paths: never for `--version`, `--mcp`,
  `--remote-agent`, `--doctor`, `--export-settings`/`--import-settings`,
  `--plugin`, `--notebook-text`, `-`, `--diff`, `--tutor` or a remote
  target, nor with no path (a headless mode added later must be listed in
  `forward_cli::forwardable`). Paths resolve against the shell's directory;
  an existing folder is sent as a folder; a name that does not exist as given
  may end in `:LINE[:COL]`. It prints where the paths went on stderr
  (`msg.forward_sent`) and exits 0; with `--wait` it first blocks until
  `closed` (exit 0), or prints `msg.forward_editor_quit` and exits 1 on
  `quit` or a dropped connection. A socket that is missing, refuses the
  connection, belongs to another user or does not answer within 2 seconds,
  a path that is not UTF-8, or an `err` reply (printed, `msg.forward_refused`)
  all mean starting normally. Outside Vix's terminals nothing is set, so
  nothing is forwarded, and `--wait` changes nothing.
- **Same user only.** The server checks the connecting process's user with
  `SO_PEERCRED` on Linux and Android and `getpeereid` on macOS and the BSDs
  (through `nix`), and drops other users' connections unanswered; the client
  checks the server the same way. Elsewhere on Unix the 0700 directory and the
  0600 socket are the only check. See `spec/security`.
- **Windows** has no forwarding: the standard library has no named pipes and
  the feature is not worth a new dependency, so `vix_terminal::forward`'s
  socket half is Unix-only, Windows terminals get no `VIX_FORWARD_SOCKET`,
  and `vix` there always starts normally (the protocol half still builds).

Tests: the protocol round trip and its refusals (`crates/vix-terminal/src/forward/tests.rs`); the
socket's modes, forwarding, `wait` ending with `closed`, `quit` and a dropped
connection, a refused request, and a missing, dead and silent socket
(`crates/vix-terminal/src/forward/socket/tests.rs`); the App opening forwarded files at their line
and column, adding folders, a wait ending when its tab closes and failing
when the App quits, the setting off, and a socket that cannot be made
(`tui/src/app/forward/tests.rs`); the client's request, its fallbacks and
which arguments forward (`tui/src/forward_cli/tests.rs`); and a real shell
seeing the socket, and not seeing it with the setting off
(`tui/tests/integration/terminals.rs`).

## As implemented in Vix

The `vix-terminal` crate owns the PTY/child/parser, scrolling, the selection, the
key and mouse encoders, the tab set and the shell integration's marks and
scripts (unit tested). The host owns the actions
in `tui/src/app/terminal.rs` (`toggle_terminal`, `terminal_key`,
`terminal_mouse`, `poll_terminal`, `terminal_running`, `terminal_visible`, …),
with no-op stand-ins in `terminal_off.rs` for a build without the `terminal`
feature; `ui::draw_terminal` renders the active screen and the tab strip. The main
loop polls fast while any terminal is open, shown or not, so output appears
promptly. Integration tests (`tui/tests/integration/terminals.rs`, Unix) drive
real shells: two tabs that each get only their own keys, switching, hiding and
closing, and scrollback paging, the cap and wheel scrolling.

## Limitations

- A remote terminal needs a connection that doesn't prompt (`BatchMode`, as
  every remote operation); with connection sharing off (Windows' OpenSSH, or
  a control directory path too long for a socket) it makes a new connection.
- Tabs are numbered, not named: `vt100` 0.16 no longer exposes the window title
  the shell sets.
- OSC 7 and the command marks are only seen when the shell prints them:
  Vix's integration covers local zsh, bash and fish; other shells, and a
  remote (SSH) or container shell, need their own. A remote terminal reports
  the remote directory, which Ctrl+click resolves through the workspace
  authority.
- Lines are counted by how far `vt100` moves a view one line back, which is
  exact while one piece of output scrolls fewer lines than the scrollback
  holds. A newline scrolls at most one, but a scroll sequence (`ESC [ 99 S`)
  scrolls a whole screen in five bytes, so a program that sends many of them
  at once with a small scrollback can shift the marks that follow.
- Select Command Output selects only what the view shows of a command taller
  than the view; Copy Command Output copies all of it.
- Ctrl+click maps the click to a character column, so a row with wide (CJK)
  characters before the path can pick the neighboring word.
- Clicking a tab in the strip does not switch to it; use `Ctrl+PgUp`/`Ctrl+PgDn`
  or the menu.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Word lookup, OSC 7 scanning, URI decoding, scrolling and the tab list use `get`, iterators and `checked_*`; mouse-report encoding carries an `RCA-EXC-2` proof (small protocol bytes). **Changed:** `Ctrl` with a character that has no control byte (a digit, a non-ASCII character) sends the character itself; it used to send an arbitrary byte (`Ctrl-1` came out as `q`). **Declared (TERMINAL-F1):** scrolling past either end goes to that end and `vt100` limits it to the lines it holds; tab selection wraps from the last tab to the first and back.
