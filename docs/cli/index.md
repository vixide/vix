# Command line

`vix [OPTIONS] [FILES]...` — see `vix --help` for the definitive, always-current
list; this page adds usage detail and the `git` integration snippets.

## Arguments

| Form | Effect |
| ---- | ------ |
| `vix` | Open the editor rooted at the current directory, restoring the previous session for this workspace (if `restore_session` is on). |
| `vix FOLDER` | Open that folder as the workspace (`vix .`, `vix ~/src/app`), as if Vix had been started inside it. |
| `vix FILE...` | Open one or more files; the last one is focused. |
| `vix FILE:LINE:COL` | Open `FILE` and jump straight to `LINE`, column `COL` (both 1-based). `:COL` may be left out, and a file that really has that name opens as named. |
| `vix -` | Read standard input into an unsaved scratch buffer instead of opening a file — e.g. `git show HEAD:path/to/file \| vix -`. |
| `vix ssh://[USER@]HOST[:PORT]/PATH` | **Experimental** (T712). Work on a folder (or file) on another machine over SSH: the remote directory becomes the workspace, and its files, explorer, search, git and tasks go through `ssh`. TRAMP's `/ssh:[USER@]HOST[#PORT]:/PATH` works too, and `ssh://HOST/~/src` starts from the remote home. Vix connects before the editor starts, so `ssh` can ask for a password or a host-key confirmation as usual; later commands share that connection. Nothing is installed remotely: it needs a POSIX `sh` and the usual commands (`cat`, `stat`, `find`, `mv`). Settings, themes and keybindings stay local. See [remote editing](../remote-editing/index.md). |

Settings import and export return exit status 1 on failure, including
a skipped import entry. Successful transfers return 0.

## Options

| Flag | Effect |
| ---- | ------ |
| `-l, --locale <LOCALE>` | UI language for this run only (e.g. `en`, `es`, `fr`, `de`, `cy`) — overrides the saved `locale` setting without persisting the change. |
| `--diff <OLD> <NEW>` | Compare the two files side by side, both editable (Tools → Compare). This is the shape a `git difftool` driver invokes with (`$LOCAL $REMOTE`) — see below. |
| `--tutor` | Launch straight into the interactive tutorial (also reachable from a running session via **Help → Tutorial**), in place of any files also passed — see `crates/vix-tutor/spec/index.md`. |
| `--doctor` | Check the environment for common setup friction (`git` on `PATH`, configured LSP servers spawnable, the active locale's spellcheck dictionary loadable, terminal color support) and print a plain pass/fail report, then exit without starting the editor. Also reachable via **Help → Run Diagnostics** — see `crates/vix-doctor/spec/index.md`. |
| `--export-settings <PATH>` | Bundle `config.toml`, macros, keybindings, the user dictionary, and the active custom theme into one file at `PATH`, then exit. Also reachable via **Vix → Export Settings…** — see `crates/vix-settings-bundle/spec/index.md`. |
| `--import-settings <PATH>` | Restore a bundle written by `--export-settings` from `PATH` (backing up any file it replaces first), then exit. Also reachable via **Vix → Import Settings…**. |
| `--wait` | In a Vix terminal, wait until the files sent to that Vix are closed, then exit; for `EDITOR` and `GIT_EDITOR` — see [below](#inside-vixs-terminal). Outside a Vix terminal Vix starts as usual. |
| `--new-window` | In a Vix terminal, start a new Vix right there instead of sending the files to the Vix that owns the terminal. |
| `--notebook-text <PATH>` | Print the Jupyter notebook at `PATH` as plain text (cells, sources and outputs) and exit; for a git `textconv` driver — see [below](#git-diff-for-notebooks). |
| `--script <FILE>` | Play the scripted session in `FILE` against a headless App (no terminal needed), then exit: 0 when every step passed, 1 when one failed, 2 when the script cannot be read or parsed. A failure prints `FILE:LINE: message` and the last screen on stderr. `VIX_SCRIPT` names the file when the flag is not given. The language, the state JSON and the smoke script are in [`spec/test`, "Scripted sessions"](../../spec/test/index.md#scripted-sessions-t1037). |
| `--size <WIDTHxHEIGHT>` | The screen a script plays on, in cells (default `120x40`, each from 1 to 1000). Only with a script. |
| `--config-dir <DIR>` | Keep configuration, the session, recent files, history, data and state under `DIR` (`DIR/config/vix`, `DIR/data/vix`, `DIR/state/vix`) instead of your own folders, so the run neither reads nor changes them; for scripts, tests and trying Vix out. `VIX_CONFIG_DIR` names the folder when the flag is not given. Programs Vix starts (git, language servers, the terminal's shell) still read their own configuration. |
| `--mcp [DIR]` | Serve the Model Context Protocol over stdin/stdout instead of starting the editor, so an AI agent can read the workspace (`DIR`, or the current directory) as Vix sees it: open buffers, symbols, outline, offline diagnostics and SQLite schemas. Read-only — see [MCP server](../mcp-server/index.md). |
| `--remote-agent` | Serve Vix's remote-agent protocol over stdin/stdout instead of starting the editor. A Vix on another machine starts this over SSH to work on this machine's files faster; not for interactive use — see [Remote editing](../remote-editing/index.md#the-remote-agent). |
| `--plugin <COMMAND> [ARG]` | Manage Rhai plugins, then exit: `install <git-url>[@rev]`, `list`, `update [name]`, `remove <name>`. A new plugin is disabled until enabled in **Vix → Plugins…** — see `docs/scripting/index.md` and `crates/vix-script/spec/index.md`. |
| `-V, --version` | Print the version (`vix 3.1.0`) and exit with status 0. Each desktop GUI answers it the same way with its own name (`vix-egui 3.1.0`), without opening a window. |
| `--version --json` | Print `{"name":"vix","version":"…","capabilities":[…]}` instead of plain text, for scripts/tooling. `capabilities` lists the optional areas compiled into this build. |
| `-h, --help` | Full flag reference (clap-generated, always in sync with the binary); exits with status 0. A desktop GUI prints the same reference without opening a window. |

## Inside Vix's terminal

In Vix's own terminal (**Tools → Terminal**), `vix` does not start a second
Vix inside the first: `vix src/main.rs:42:7`, `vix a.rs b.rs` or `vix lib/`
send the files (at their line and column) and folders (added to the workspace,
as **Add Folder to Workspace** does) to the Vix that owns the terminal, which
shows them in place of the terminal. `vix` prints where they went on stderr
and exits 0:

```text
vix: sent 1 path(s) to the Vix running in /home/me/src/app (pid 4242)
```

- **`--wait`** keeps `vix` running until every file it sent is closed in Vix
  (exit 0), or Vix quits first (a message and exit 1). Each Vix terminal sets
  `EDITOR` and `GIT_EDITOR` to `vix --wait` (the full path of the running
  executable), so `git commit`, `git rebase -i` and `crontab -e` open in Vix
  and carry on when you close the tab. Your own choice wins: `EDITOR` is left
  alone when you set `EDITOR` or `VISUAL`, and `GIT_EDITOR` when you set
  `GIT_EDITOR`, `VISUAL` or `EDITOR`, or set `core.editor` in your git
  config (checked in the workspace when the terminal opens).
- **`--new-window`** starts a new Vix right there instead.
- Only a plain open of files and folders is sent: `vix -`, `--diff`,
  `--tutor`, a remote target and the modes that print and exit (`--version`,
  `--doctor`, `--mcp`, …) behave as anywhere else, and so does a bare `vix`.
- If the Vix that owns the terminal does not answer (it was killed, say),
  `vix` starts normally.
- Turn it off with the `terminal_forward` setting (on by default); terminals
  opened afterwards set nothing.
- Unix only (Linux, macOS, the BSDs): on Windows Vix's terminal sets nothing
  and `vix` always starts normally.

How it works and its security are in
`crates/vix-terminal/spec/index.md`, "Opening files in this Vix".

## `git difftool`

Point `git difftool` at `vix --diff`:

```ini
# ~/.gitconfig
[difftool "vix"]
	cmd = vix --diff \"$LOCAL\" \"$REMOTE\"
[diff]
	tool = vix
```

```sh
git difftool                # every changed file, one at a time
git difftool HEAD~1          # against a specific revision
git difftool --dir-diff       # not applicable — vix compares one file pair
```

Both sides open as ordinary, editable tabs side by side: **Tools → Compare →
Next/Previous Difference** step through the changes, **Copy Change to
Left/Right** copy the change at the cursor across (like vimdiff `do`/`dp`), and
saving a side saves that file. Git passes the old version as a temporary copy
(`$LOCAL`), so edits worth keeping go on the right (`$REMOTE`, your working-tree
file). **Show as Unified Diff** opens the read-only unified view.

## `git mergetool`

Merge-conflict resolution doesn't need a dedicated flag: a file with
unresolved `<<<<<<<`/`=======`/`>>>>>>>` markers opens normally, and Vix's
built-in conflict tool (`crates/vix-conflict-tool/spec/index.md`) resolves
the block under the cursor with ours/theirs/both — no special CLI shape
required, just point `mergetool` at the merged file:

```ini
# ~/.gitconfig
[mergetool "vix"]
	cmd = vix \"$MERGED\"
	trustExitCode = false
[merge]
	tool = vix
```

```sh
git mergetool
```

`trustExitCode = false` is intentional: Vix doesn't report a resolved/
unresolved outcome via its exit code (a TUI editor's exit code reflects
whether it launched and ran, not whether the user finished resolving
anything), so `git` should ask whether the merge succeeded rather than
trust the process result — its normal behavior for `trustExitCode = false`.

## `git diff` for notebooks

A notebook's JSON makes a poor diff. Have git show its cells instead:

```ini
# .gitattributes (in the repository)
*.ipynb diff=ipynb

# ~/.gitconfig
[diff "ipynb"]
	textconv = vix --notebook-text
```

`git diff` and `git log -p` then show each cell as `# %% [code] In[3] id=…`,
its source, and its outputs after `# > `. The file itself is unchanged; see
[Jupyter → Notebooks](../jupyter/index.md#notebooks).

## Man page

```sh
man vix
```

works when Vix came from a Linux package (`.deb`, `.rpm`, `.apk` or Arch). In
3.5.1 the other ways to install do not put the page where `man` looks:

- **Homebrew** keeps the file beside Vix's other files:
  `man "$(brew --prefix)/share/vix/vix.1"`.
- **The release archives** hold `vix.1`: unpack one and run `man ./vix.1`.
- **The shell and PowerShell installers, npm and cargo** do not install it.

See [`docs/getting-started/index.md`](../getting-started/index.md#install).
It's generated from this same flag set (`cargo run --example
generate_man`, see `spec/ci/index.md`), so it never drifts from what
`--help` above actually shows.
