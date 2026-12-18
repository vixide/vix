# Integrated Terminal

Run a shell without leaving Vix™. **Tools → Terminal** (or the command palette)
opens a real interactive terminal — your usual shell, in the workspace directory —
right inside the editor.

## Using it

- Open with **Tools → Terminal**. Vix launches your shell (`$SHELL`, or `/bin/sh`;
  `cmd.exe` on Windows) on a pseudo-terminal.
- Type as you would in any terminal: full-screen programs (`vim`, `htop`, `git`
  pagers), colors, and the cursor all work — output is parsed with a real terminal
  emulator (`vt100`).
- **Hide** the terminal with `Ctrl+]` (or **Tools → Terminal → Show/Hide
  Terminal**). Hidden terminals keep running; show them again the same way.
- **Close** a terminal with **Tools → Terminal → Close Terminal**. When its
  shell exits, the tab stays, marked as exited: press Enter to restart the
  shell, or any other key to close the tab.

While the terminal is shown it receives every keystroke (so Vix's own shortcuts
are paused), apart from a few chords of its own:

| Keys | Does |
|------|------|
| `Ctrl+]` | Hide the terminal and return to the editor |
| `Shift+PgUp` / `Shift+PgDn` | Scroll back / forward a page |
| `Shift+Home` / `Shift+End` | Jump to the oldest kept line / back to the live screen |
| `Ctrl+PgUp` / `Ctrl+PgDn` | Previous / next terminal |
| `Ctrl+Up` / `Ctrl+Down` | Previous / next command ([below](#commands-and-their-output)) |

The terminal resizes with the window so programs lay out correctly.

## Several terminals

**Tools → Terminal → New Terminal** opens another shell as a new tab. With more
than one, a row of numbered tabs shows above the screen, the active one
highlighted. Switch with `Ctrl+PgUp` / `Ctrl+PgDn` or **Next Terminal** /
**Previous Terminal**; **Close Terminal** stops the active one.

## Scrollback

Each terminal keeps its last 2000 lines. Scroll back with `Shift+PgUp` or the
mouse wheel; the title says how far back you are, and typing anything returns to
the live screen. Change how many lines are kept with the `terminal_scrollback`
setting (at most 50 000; `0` keeps none); it applies to terminals opened
afterwards.

## Commands and their output

When the shell is zsh, bash or fish, Vix starts it with its shell
integration, so the shell tells the terminal where each prompt and each
command's output start and how the command ended. Then:

- **A mark beside each prompt**, on the terminal's left edge, says how its
  command went: `✓` succeeded, `✗` failed, `●` still running.
- **Go to a command** with `Ctrl+Up` / `Ctrl+Down`, or **Tools → Terminal →
  Previous Command** / **Next Command**: the view scrolls to that command's
  prompt. Past the last command it returns to the live screen; typing does
  too.
- **Select Command Output** selects the output of the command you went to,
  or of the last command, and **Copy Command Output** copies all of it to the
  clipboard, however far it scrolled.

Your own `.zshrc`, `.bashrc` and fish configuration still run, and Vix never
edits them: it gives its scripts to the shell the way the shell takes
startup files (`ZDOTDIR` for zsh, `--init-file` for bash, `-C` for fish),
from Vix's state directory. Turn it off with the `terminal_shell_integration`
setting (on by default); it applies to terminals opened afterwards. A shell
that prints these marks itself (fish 4, or your own iTerm2 or VS Code
integration) works too, and so does any other shell set up to print them
(OSC 133). A remote workspace's shell gets no integration from Vix.

The terminal answers the device attributes, status and cursor position
queries that shells and other programs send, so fish 4 draws its first
prompt at once instead of waiting 10 seconds and printing a warning.

## Mouse and copy

- **Select** text by dragging with the left button; letting go copies it to the
  clipboard. **Tools → Terminal → Copy Terminal Text** copies the selection, or
  the whole visible screen when nothing is selected.
- **Programs that use the mouse** (`htop`, `vim` with `mouse=a`, `tmux`) get your
  clicks, drags and wheel. Hold `Shift` to select text in Vix instead.

## Terminal and editor together

- **Open from output.** `Ctrl+click` on a path in the terminal (including
  scrollback) opens it in the editor and hides the terminal. `path`,
  `path:line` and `path:line:col` work, resolved against the terminal's own
  directory and then the workspace root. If the word is not a file, the whole
  row is read like [task](../tasks/index.md) output, so compiler errors,
  Python tracebacks and similar lines jump to their location. Nothing found:
  the click does nothing.
- **Working directory.** If your shell announces its directory (OSC 7,
  which Vix's zsh, bash and fish integration sends from the prompt), relative
  paths resolve against it. Without that, they resolve against the directory the
  terminal started in.
- **`vix` in the terminal opens here.** `vix FILE[:LINE[:COL]]` or `vix FOLDER`
  typed in the terminal opens the file (or adds the folder) in this Vix instead
  of starting a second one inside it, and `git commit` opens its message here,
  finishing when you close the tab (the terminal sets `EDITOR` and
  `GIT_EDITOR` to `vix --wait` unless you chose an editor). `--new-window`
  starts a Vix there anyway; the `terminal_forward` setting turns it off. Not
  on Windows. See [Command line](../cli/index.md#inside-vixs-terminal).
- **Send Selection to Terminal** (`terminal.send_selection`) runs the editor's
  selection, or its current line, in the active terminal and presses Enter. It
  opens a terminal if none is open.
- **Restart Terminal** (`terminal.restart`) starts the same command again in
  place, keeping the screen and scrollback.
- **Toggle Terminal Key Capture** (`terminal.toggle_capture`, or `Ctrl+\`)
  chooses whether `Ctrl` and `Alt` chords go to the shell (the default) or fall
  through to the editor while the terminal stays open; the title says
  `editor keys` while capture is off.

## Notes

- In a remote workspace every terminal is a shell on the remote machine; see
  [Remote editing](../remote-editing/index.md).

See the specification at `crates/vix-terminal/spec/index.md`. For one-off, non-interactive
commands whose output you want to keep, use **Tools → Run Command** (it streams to
the bottom dock) or define a [task](../tasks/index.md).

---

Vix™ and Vix IDE™ are trademarks.
