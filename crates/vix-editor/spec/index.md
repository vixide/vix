# Editor

Editor host: the `CodeEditor` widget wrapper and the pane tree. The center pane
of Vix is the **editor**: the text-editing surface where every
open file lives. It is a full code editor with Tree-sitter syntax highlighting,
unlimited undo/redo, multi-line selection, system-clipboard cut/copy/paste,
mouse support, and optional soft wrap. Each open file is a **tab**; the active
tab's buffer fills the editor area, and the status bar shows its 1-based
line/column.

This page documents the core editing surface and the commands that act on it,
grouped as they appear in the **Edit** menu, plus the **View → Editor** display
toggles. Search-and-replace, broader cursor navigation (position history, go to
definition/symbol), and spell-checking each have their own pages and are
cross-referenced rather than duplicated here.

A `TabVersion` identifies one open tab at its current path and edit
revision. A new tab gets a fresh identity even when the same file opens
again or two untitled tabs contain identical text. Deferred edits check
the version before changing text.

## The editor widget

The editor is backed by the bundled `editor_core` crate. Each buffer is one
`editor_core` editor instance with its own undo/redo history, selection, scroll
offset, and highlight cache. The host (`crates/vix-editor/src/editor.rs`) addresses the cursor as a
flat character offset internally and converts to/from 1-based line/column for the
status bar and go-to-line.

Capabilities:

- **Syntax highlighting** — Tree-sitter grammars, selected from the file name's
  extension. A file with no extension takes its language from a `#!` line
  naming `sh`/`bash`/`zsh`/`dash`/`ksh`/`ash`, `python`/`pypy`, `node`, or
  `ts-node`/`tsx`, directly or through `/usr/bin/env` (T658); version suffixes
  like `python3.12` are ignored. Anything else falls back to plain `text`. With a
  custom JSON theme active, tokens are colored per the theme's syntax palette;
  the default monochrome themes show foreground only (no token colors). See
  [Themes](../../vix-theme/spec/index.md).
- **Undo / redo** — a per-buffer history of edits, with no fixed depth limit.
- **Selection** — a single contiguous range with an anchor and an active end.
  Selections can span multiple lines and drive cut/copy, case transforms, and
  comment toggling.
- **System clipboard** — cut/copy/paste use the OS clipboard, with an in-process
  fallback when the system clipboard is unavailable.
- **Mouse** — click to place the cursor, drag to select, and wheel-scroll. The
  click/drag position maps screen cells to character offsets accounting for the
  line-number gutter and soft wrap.
- **Soft wrap** — long lines optionally wrap to the viewport width instead of
  scrolling horizontally (toggle below).
- **Marks** — the editor draws several independent underline/gutter channels:
  search hits, spell-check misspellings, LSP diagnostics, and Git diff gutter
  bars. These are owned by their respective features; the editor only renders
  them.
- **Bracket matching** — the partner of the bracket under the cursor is
  highlighted, and a command jumps to it (see below).
- **Auto-pairing** — typing an opening `(` `[` `{` `"` `'` `` ` `` inserts the
  matching closer and leaves the cursor between them; with a selection it wraps
  the selection; typing a closer that already sits next to the cursor steps over
  it; Backspace inside an empty pair deletes both. Quotes are left alone next to a
  word character. Controlled by the host `auto_pair` flag
  (`Editor::set_auto_pair`); the implementation is `auto_pair` / `auto_pair_backspace`
  in `crates/vix-editor-core/src/editor_input.rs`. Off-by setting via **View → Editor →
  Auto-Pair Brackets** (`view.auto_pair`).
- **Bracket / quote auto-pairing** — typing an opener `( [ { " ' ``` inserts the
  matching closer and leaves the cursor between them; with a non-empty selection
  it wraps the selection instead; typing a closer when it already sits at the
  cursor steps over it. Quotes are not paired next to a word character (so
  apostrophes in prose/identifiers are untouched).
- **Auto-indent** — pressing Enter copies the current line's leading indentation
  (and the language's brace-depth indent) onto the new line.
- **Multiple cursors** — `Ctrl+D` adds the next occurrence of the word/selection
  as a caret, `Alt`+click adds one, and editing/movement then apply at every
  caret at once (see `crates/vix-editor/spec/multiple-cursors/index.md`).
- **Smart indent** — pressing Tab inserts the buffer's configured indent string
  (spaces or a tab).

Image files (`.png`, `.jpg`, `.gif`, and similar) open in a view-only image tab
rather than the text editor; editing commands are no-ops on those tabs. The
terminal is asked which image protocol it speaks (kitty, iTerm2, Sixel, or
half blocks) the first time an image is opened, not at startup
(`App::image_probe`, installed by the terminal front end, T749): the probe is
a round trip of terminal queries every launch used to pay for, ~250 ms on a
terminal that doesn't answer them, although most sessions show no image.

PDF files (`.pdf`) open in a read-only PDF tab that renders one page at a time
through the same image path, with a text view for search and copy (T803); see
[`pdf/index.md`](pdf/index.md).

**Opening a file** reads it through the authority's `stream_text_guarded`
(T749): plain UTF-8 streams straight into the new buffer's rope
(`CodeEditor::from_rope`, language detection reading only the first line for
a shebang), so opening a 100 MB file holds about 100 MB, not that plus a
`String` copy; any other encoding is decoded whole, as before.

**Reloading clean buffers** (`Editor::reload_clean_from_disk_checked`, after
a branch switch or an external change) reads each file through the same guard
as open (`vix_fileops::read_text_guarded`, T571/T656). The older
`reload_clean_from_disk` does the same but returns only the count. A path now a FIFO or device, a
file past the size limit, or a binary file is not reloaded: the buffer keeps
its text and the refusal is returned in `Reload::refused` for the App to
report as a warning. Non-UTF-8 text reloads lossily and read-only, as on open.
A buffer already past the limit (the user confirmed opening it large) is
re-read under the hard ceiling instead. Dirty buffers are never reloaded. A
buffer that is not reloaded keeps its recorded version, so a later save still
finds the file changed (T1118).

### The graphics probe (T935)

The probe must leave nothing reading the terminal once it returns. On Unix
it writes the image library's query (`ratatui_image` `cap_parser::Parser::query`:
a kitty graphics query, `ESC [ c`, `ESC [ 16t`, then `ESC [ 5 n`) and reads
the answer on the calling thread, one byte at a time, from the input the
event loop reads (standard input when it is a terminal, else `/dev/tty`),
each read after a `poll` with a timeout (`tui/src/graphics_probe.rs`):

- It stops at the answer to the closing `ESC [ 5 n`, so a key pressed after
  the answer is left for the event loop.
- It gives up when the terminal is quiet for 250 ms (`QUIET`) or the whole
  answer takes over 2 s (`LIMIT`), and then nothing is left reading: the
  library's own `Picker::from_query_stdio` reads on a thread that, when the
  terminal never answers (tmux with no outer terminal, some terminals and
  pipes), stays blocked in a read after the query times out and takes the
  next key, so Vix waited for input that was gone.
- With no answer it falls back as the library does: half blocks, or the
  environment's guess (iTerm2 under some terminals) when the terminal reports
  its size in pixels. A kitty or Sixel answer is used only with a cell size.
- WezTerm and Konsole are not asked about kitty or Sixel (the library does
  not trust either there).
- A key typed while the probe waits for an answer is read by the probe and
  lost; an answer that arrives after the probe gave up reaches the event
  loop as input. Both are limited to the probe's quarter second.

On Windows the console input is not a file descriptor to poll, so the
library's probe is used, with the same 250 ms timeout.

Tests: `graphics_probe::tests` (the answer is read up to the status report
and no further; with no answer the probe gives up and a key written after
reaches the next reader; trickling answers stop at the limit; picker
fallbacks) and `e2e_tmux::an_image_on_the_command_line_leaves_the_keyboard_working`
(every key reaches Vix after an image on the command line, with no resend).

## Editing commands

The **Edit** menu groups the commands that act on the active buffer. Leaf
commands and their shortcuts:

| Command | Action | Shortcut |
|---|---|---|
| Undo | `edit.undo` | `Ctrl+Z` |
| Redo | `edit.redo` | `Ctrl+Shift+Z` |
| Cut | `edit.cut` | `Ctrl+X` |
| Copy | `edit.copy` | `Ctrl+C` |
| Paste | `edit.paste` | `Ctrl+V` |
| Toggle Comment | `edit.toggle_comment` | `Ctrl+/` |

Cut, paste, undo, and redo mark the buffer dirty and promote an ephemeral
preview tab to a permanent one. Copy does not modify the buffer. Cut and copy
operate on the current selection; paste inserts at the cursor (replacing any
selection).

The Edit menu also contains five submenus — **Select**, **Move**, **Go**,
**Find**, and **Case** — described in the following sections.

### Comment toggle

**Toggle Comment** (`Ctrl+/`) comments or uncomments the cursor's line, or every
line touched by the selection. The editor picks the correct comment token for the
buffer's language. The shortcut also responds to `Ctrl+7` and `Ctrl+_` (the same
physical key on many layouts).

## Cursor navigation — the Go submenu

The **Edit → Go** submenu jumps the cursor without selecting. Commands that may
move off-screen scroll the target back into view.

| Command | Action | Behavior |
|---|---|---|
| Go to Line… | `nav.goto_line` | Opens the palette seeded with `:` to type a line (and optional column). |
| Line Start | `edit.line_start` | Column 0 of the current line. |
| Line End | `edit.line_end` | End of the current line. |
| Paragraph Start | `edit.para_start` | First line of the current paragraph. |
| Paragraph End | `edit.para_end` | End of the last line of the current paragraph. |
| Section Start | `edit.section_start` | First line of the current section. |
| Section End | `edit.section_end` | End of the last line of the current section. |
| Document Start | `edit.go_first` | Very start of the buffer. |
| Document End | `edit.go_last` | Very end of the buffer (past the last character). |

Definitions:

- A **paragraph** is delimited by blank (empty or whitespace-only) lines. From a
  blank line, Paragraph Start climbs to the paragraph above.
- A **section** is a larger unit, delimited by a run of two or more consecutive
  blank lines.

Additional cursor keys handled directly by the editor (not in the menu):

- **Home** is *smart Home*: it jumps to the first non-blank character of the
  line, or to column 0 if already there (or if the line is blank). Pressing Home
  again toggles between the two.
- **End** goes to the end of the current line.
- **Delete** forward-deletes at every caret: its selection, else the one character to the right (never a whole indent unit), and nothing at the end of the buffer. `delete_forward` is `vix-editor-core`'s `Editor::delete`, one undo step that puts the cursor and selection back.
- **Page Up / Page Down** move the cursor by roughly one viewport height.
- **Match Bracket** (`edit.match_bracket`, `Ctrl+]`) jumps to the partner of the
  bracket at or just before the cursor; a no-op when the cursor is not on a
  bracket.
- **Go → Sentence → Next / Previous** (`nav.sentence_next`,
  `nav.sentence_prev`) move to the first sentence start after the cursor,
  or the last one before it (`vix_textops::sentence_starts`'s definition),
  and do nothing when there is none. They read the buffer's rope from the
  cursor outward through `vix_textops::sentence_start_from` /
  `sentence_start_before`, only as far as the start they land on, never a
  copy of the whole buffer (T830); a unit test compares them with the old
  whole-text scan at every offset of a table of texts and of generated ones.
- **Go → Sentence → Start / End / Number** and **Go → Word → Start / End /
  Next / Previous / Number** (`nav.sentence_start`, `nav.sentence_end`,
  `nav.goto_sentence`, `nav.word_*`, `nav.goto_word`) read the rope too
  (T851): Start and Previous back from the cursor, End and Next forward from
  it, each only to the start (or end) it lands on; Number counts starts from
  the top of the buffer and stops at the one it lands on. A word start is a
  word char (alphanumeric or `_`) not preceded by one; Word → End skips any
  non-word chars under the cursor, then the word after them; Sentence → End
  is the next sentence start moved back over the whitespace before it, or
  the buffer's end. A unit test compares every one with the pre-T851
  whole-text scan at every offset of a table of texts, of generated ones and
  of a rope of many chunks.

For position history (`Alt+Left` / `Alt+Right`), go to definition (`F12`), go to
symbol, and the `path:line[:col]` open syntax, see
[Navigation](../../../spec/navigation/index.md).

## Selection commands — the Select submenu

The **Edit → Select** submenu changes what is selected.

| Command | Action | Shortcut |
|---|---|---|
| Select More | `edit.select_more` | `Ctrl+Shift+→` |
| Select Less | `edit.select_less` | `Ctrl+Shift+←` |
| Select Line | `edit.select_line` | |
| Select Paragraph | `edit.select_paragraph` | |
| Select Section | `edit.select_section` | |
| Function (Inside) / (Around) | `edit.select_function_inside` / `edit.select_function_around` | |
| Class (Inside) / (Around) | `edit.select_class_inside` / `edit.select_class_around` | |
| Parameter (Inside) / (Around) | `edit.select_parameter_inside` / `edit.select_parameter_around` | |
| Select All | `edit.select_all` | `Ctrl+A` |

- **Select More / Select Less** grow or shrink the active end of the selection by
  one word boundary (right or left respectively). A word is a run of
  alphanumeric characters and underscores.
- **Select Line** selects the current line including its trailing newline, so it
  can be cut as a whole line.
- **Select Paragraph** and **Select Section** select the whole paragraph or
  section under the cursor (same blank-line / blank-run delimiters as the Go
  commands).
- **Function / Class / Parameter (Inside / Around)** select a Tree-sitter
  textobject (T616): the function, class-like type or parameter around the
  cursor, either its interior or the whole of it. Repeating grows to the
  next enclosing one, and **Shrink Selection** (no language server) steps
  back. **Go → Function / Class → Next / Previous** (`nav.next_function`,
  `nav.prev_function`, `nav.next_class`, `nav.prev_class`) jump between
  their starts. See `crates/vix-editor-core/spec/textobjects/index.md`.
- **Select All** selects the entire buffer.

The mouse also selects: click-and-drag extends a selection, and `Ctrl+C` copies
it. (Single-line text fields used by the Vix menu's Website/Email dialogs are the
same widget, so their text is selectable and copyable too.)

## Line move — the Move submenu

The **Edit → Move** submenu reorders lines.

| Command | Action | Shortcut |
|---|---|---|
| Move Line Up | `edit.move_line_up` | `Alt+↑` |
| Move Line Down | `edit.move_line_down` | `Alt+↓` |

Each command swaps the cursor's line with the row above or below and scrolls it
back into view. **Duplicate Line** (`edit.duplicate_line`) copies the cursor line
(or the selection) is also available via the command palette.

## Case transforms — the Case submenu

The **Edit → Case** submenu rewrites the selected text into a chosen case. Each
transform applies to the current selection.

| Command | Action | Example |
|---|---|---|
| Upper | `edit.case_upper` | `FOO BAR` |
| Lower | `edit.case_lower` | `foo bar` |
| Title | `edit.case_title` | `Foo Bar` |
| Kebab | `edit.case_kebab` | `foo-bar` |
| Snake | `edit.case_snake` | `foo_bar` |
| Camel | `edit.case_camel` | `fooBar` |
| Pascal | `edit.case_pascal` | `FooBar` |

See also [Case](../../vix-case/spec/index.md).

## Find — the Find submenu

The **Edit → Find** submenu drives in-buffer search. It is summarized here and
documented fully in [Find and replace](../../vix-find-panel/spec/index.md).

| Command | Action | Shortcut |
|---|---|---|
| Find… | `edit.find` | `Ctrl+F` |
| Find Next | `edit.find_next` | `Ctrl+G` |
| Find Previous | `edit.find_prev` | `Ctrl+Shift+G` |
| Find Selection | `search.next_selection` | `Alt+N` |
| Search Workspace to Dock | `search.workspace_dock` | |

## View → Editor display toggles

The **View → Editor** submenu controls how the editor surface is drawn. Each
toggle applies to every open buffer at once.

| Toggle | Action | Effect |
|---|---|---|
| Line Numbers | `view.line_numbers` | Show/hide the line-number gutter. |
| Whitespace | `view.whitespace` | Show/hide visible-whitespace glyphs (spaces, tabs). |
| Scroll Bar | `view.scrollbar` | Show/hide the editor scrollbar. See [Scrollbars](scrollbars/index.md). |
| Soft Wrap | `view.soft_wrap` | Wrap long lines to the viewport instead of scrolling horizontally. |
| Spellcheck | `view.spellcheck` | Toggle the misspelling underline. See [Spellcheck](../../vix-spellcheck/spec/index.md). |

The same submenu also holds tab navigation: **Next Tab** (`Ctrl+Tab`) and
**Previous Tab** (`Ctrl+Shift+Tab`), which cycle through open buffers.

Line-number, whitespace, and soft-wrap settings are persisted in
[Settings](../) and re-applied to every buffer when changed.

## As implemented in Vix

`crates/vix-editor/src/editor.rs` is the host wrapper. It owns the tab strip (`Editor`, a `Vec<Tab>`
plus the active index) and the global display settings (`line_numbers`,
`show_whitespace`, `soft_wrap`, `indent`). Each `Tab` wraps one
`editor_core::editor::Editor` (re-exported as `CodeEditor`), its file path, dirty
flag, ephemeral-preview flag, and optional image protocol. The wrapper implements
the cursor-jump and selection commands (`cursor_line_home`, `cursor_line_end`,
`cursor_paragraph_start/end`, `cursor_section_start/end`, `cursor_document_start/end`,
`select_line`, `select_paragraph`, `select_section`, `select_word`,
`jump_matching_bracket`, `move_line`, `duplicate_line`, `delete_forward`,
`page_up`, `page_down`) on top of the `editor_core` primitives, and converts the
flat character offset to 1-based line/column via `cursor_1based`.

`crates/vix-menu/src/lib.rs` defines the **Edit** menu and its `Select`, `Move`, `Go`, `Find`,
and `Case` submenus, plus the **View → Editor** submenu, as static action tables.
Each item carries an `action` string that `App::run_action` in `tui/src/app.rs`
dispatches; the command palette reuses the same action names.

The `editor_core` crate (`crates/vix-editor-core/src/editor.rs`) provides the underlying
buffer, Tree-sitter highlighting and highlight cache, undo/redo, selection
anchor/extend, the OS clipboard with in-process fallback, mouse hit-testing
(`cursor_from_mouse`, `handle_mouse_down/drag`), soft wrap, and the separate mark
channels (`marks`, `spell_marks`, `diagnostic_marks`, `gutter_marks`). Cut, copy,
paste, undo, redo, comment toggle, select-all, and duplicate are applied as
`editor_core` actions from `App::run_action`.

## The starting untitled tab

Vix starts with one empty, untitled tab. A tab with no file is titled (and
`Tab::display_path` reads) with the translated word `ui.untitled`, in every
locale, never a hard-coded English "untitled". The tab strip and its click
hit-testing both measure a title in display cells (`unicode-width`), not
characters, so a wide title (a CJK file name, or a translated "untitled" such
as 未命名) is clicked where it is drawn. The first file opened takes it over
instead of opening beside it, as in other editors: `Editor::open` replaces the
active tab when it is the only tab and `Tab::is_pristine_scratch` (no path, not
dirty, no text, and no edit ever made). An untitled tab someone typed in, even
one emptied again, is kept, and so is any untitled tab once more than one tab
is open. The App counts a file as newly opened by whether its path was already
open (not by the tab count), so crash-backup offers and persistent undo still
apply to it.

The status line's "Opened …" names a file inside the workspace by its path
relative to the workspace root (`App::root_relative`), as typed on the
command line, also when a jump (Go to Definition, a search result) opened it
by absolute path; a file outside the workspace keeps its full path.

Open tabs hold canonical paths while the workspace root is kept as given, so
a root opened through a symlink (macOS's `/tmp` is `/private/tmp`, or a
symlinked project directory) spells the same file two ways. Every surface
that names or looks up the active file relative to the root matches it by
either spelling (`App::path_under_root` and `App::root_relative`, over
`relative_under`, which compares both sides canonicalized through the
authority when the plain prefix does not match): Org's stored links, agenda
lock and capture annotation; the directory editor's label; git's change
gutter, hunk staging and reverting, file history, open-at-revision and diff of
the active file; the test-at-point command and its code lens; snippet
`RELATIVE_FILEPATH` and `WORKSPACE_FOLDER`; the project-replace and
edited-results review lines; and the picker preview's title. Lists built by
walking the root itself (the file index, explorer, roam and agenda file
lists, the file finder) share its spelling and keep a plain prefix test.

## Tabs parsed when first shown (T1039)

While `Editor::open_dormant` is set, a file opened goes into a tab whose
syntax parse waits (`vix_editor_core::Code::from_rope_dormant`); the App
sets it around a session restore only. `Editor::wake_shown` runs that parse
for every tab on screen (the active one and each split pane's) and returns
how many woke; the App calls it at the start of every frame, so a tab is
highlighted the first time it is drawn. Test: `crates/vix-editor/src/wake.rs`.

## Normalizing on save

A save may remove trailing spaces and tabs and add a final newline
(`SaveOptions`), in the file and in the buffer as one undo step. Line breaks
are kept, and the added newline is the buffer's own ending
(`Editor::new_line`), so a CRLF file stays CRLF (T1123). Test:
`tui/tests/integration/text_fidelity.rs::a_crlf_file_stays_crlf`.

## Save-conflict check (T713, T1118, T1119)

`Flags::CHECK_CONFLICTS` (off by default for a bare `Editor`; the App turns it
on for every workspace, local and remote) makes saves refuse to overwrite a
file that changed on disk since the buffer last saw it. Each `Tab` carries a
`DiskStamp` (`Unknown`, `Missing`, or `Seen(FileStat)`), captured through the
authority only while the flag is on, and beside it the text of that version (a
rope clone). It is captured before the file is read (on open, reload, Revert
and Reopen with Encoding, so a change in between shows up as a spurious, safe
conflict rather than a missed one) and after every write of Vix's own. A reload
or reopen that is refused or fails keeps the old version. With the flag off no
stat is taken and saves write unconditionally.

`Tab::check_disk` compares a file's stat with the recorded version
(`DiskState`):

- **Same**: the same length and full modification time (not rounded to
  seconds).
- **Touched**: the time moved and the bytes, read again, did not; the new time
  is recorded and nothing is asked.
- **Changed**: another length or kind, or other bytes, or a file where there
  was none.
- **Missing**: the file the tab read or wrote is not there.

A change that keeps both the length and the modification time is not seen. A
remote shell authority reports whole seconds, so there that means a change
within the same second.

`save_active` writes with `Authority::write_atomic_if_unchanged` and fails with
a `WriteConflict`, writing nothing, when the file is Changed or Missing.
`save_active_overwriting` skips the check (the user chose to overwrite). Save
As never checks (it has its own overwrite question). The check costs one stat
before each write, and a read of the file only when its time alone moved.

**A deleted file (T1119).** `Tab::mark_gone_from_disk` marks a tab whose file
was deleted or moved away: the buffer may be the only copy, so the tab counts
as unsaved (and is no longer a preview tab), and its title says so.
`Tab::mark_back_on_disk` removes the mark, and makes a buffer that was clean
and has not been edited since clean again. A save the user asks for creates a
marked file again; an automatic save (`Flags::AUTOMATIC_SAVE`) does not.

### What the App does with it

- **Save** (`Ctrl+S`) on a Changed file asks (`ConfirmKind::SaveConflict`):
  `o` overwrites, `c` compares the buffer with the file, `n` or Esc keeps both.
  The question is drawn over an edit surface whose own Save raised it.
- **An automatic save** (interval, focus lost) asks nothing: it skips the file,
  says so once in Messages, and the buffer stays unsaved.
- **Save All** skips it and names it in the status line and Messages.
- **The once-a-second poll** reports only what another program changed: Vix's
  own writes match the recorded version. A clean buffer is reloaded, an unsaved
  one gets one warning. A missing file marks its tab and warns once, and Close
  and Quit look again before deciding there is nothing to ask. A file that
  comes back unchanged clears the mark.

Tests: `tui/src/app/disk_watch/tests.rs`, `crates/vix-editor/tests/disk_versions.rs`.

### Who else writes an open file

| Writer | How it is covered |
| --- | --- |
| Save, Save All, auto-save, focus-lost save, Save with Encoding, a Cowork guest's save | Checked: all write through `App::write_active_to_disk` |
| Format on save (language server, Prettier), commit-cleanup formatting | They change the buffer and save it the same way, so checked; the first write of the pair records what it wrote |
| Table, outline, SQL, JSON/YAML, notebook and byte editors over a tab | They put their text in the buffer and run Save, so checked |
| Byte editor over a binary file that has no tab | Own check: a file that changed since it was read or last written is not written, Messages says so, and saving again overwrites it |
| Replace in Files, structural replace, editable search results, rename and link rewrites | Read the file again immediately before writing and skip one that changed since the preview; they record what they wrote |
| Undo of a multi-file edit | Refuses a file whose text is not what the edit left; records what it wrote |
| Org writers (refile, capture, agenda, Roam) | `App::org_replace` refuses a file that changed since it was read, then reloads clean tabs; a new note is written only where no file is |
| Commit cleanup's own file rewrite | Skips a file with unsaved edits or unstaged changes, reads and writes at once, then reloads the clean tab |
| Language-server workspace edits | An open file is changed in its buffer only, and saved by Save |
| AI agent edits | The buffer is changed, and saved by `save_active_within`, which is checked unless the user chose to overwrite |
| Config files that commands append to (debug target, CMake and IDE setup) | Not checked: they read and append at once; a tab with unsaved edits on the same file is then asked before it saves |
| Recovering an interrupted save | Not checked: the user chose, in that dialog, to write the copy back over the file |
| Save As and exports (grid rows, theme) | Not checked against the tab: each has its own overwrite question |
| Git and other programs (checkout, discard, a task's formatter) | Outside changes: a clean tab reloads, and an unsaved one is asked before it saves |

## Emacs locks (T1013)

Emacs marks a file it is editing with a lock beside it, `.#name`: a symbolic
link (or, where links are not available, a small file) naming the owner: user
name, host name, process id and boot time. When the user saves a local file that has such a lock,
the App asks first, naming the owner: `y` saves anyway, `n` or Esc cancels
(`status.save_cancelled_lock`). Saying yes covers that one save; the next
asks again. An automatic save of a locked file is skipped without a question
and the buffer stays unsaved. Vix never creates or removes a lock. Any lock
asks, a stale one included: telling a lock a crashed Emacs left from a live
one would need the process table. A remote workspace's locks are not read.
Tests: `tui/src/app/emacs_lock.rs::saving_a_file_emacs_has_locked_asks_first`,
`tui/src/app/emacs_lock.rs::an_automatic_save_of_a_locked_file_is_skipped_quietly`,
`tui/src/app/emacs_lock.rs::the_lock_names_its_owner`.

## The version a buffer's text came from (T1122)

`Tab::base_version` is the `DiskStamp` of the file as the buffer's text was
last read from or written to it (open, reload, reopen with an encoding, save),
captured whether or not `Flags::CHECK_CONFLICTS` is on. It takes no part in
the save-conflict check (`Tab::disk_stamp` does); the App's hot exit records
it in the buffer's backup
([hot exit](../../vix-undo-store/spec/hot-exit/index.md)).

## A buffer's lifetime (T805)

Each `Tab` carries a `Retention`: `Ordinary` (every buffer by default) or
`MemoryOnly`, a sensitive result whose text stays in memory until it is
saved. `Editor::new_memory_only_tab(content, name_hint)` opens an untitled,
dirty tab like `new_tab_with_content_as` with that lifetime, and
`Tab::is_memory_only` reads it. The App's hot exit never backs such a buffer
up, its Vi and Helix registers stay off the system clipboard, and ghost-text
completion does not send it to an AI provider (see
[the FHIR spec](../../vix-fhir/spec/index.md#result-lifetime-t805), which
opens these tabs). `save_active_as` that succeeds is the deliberate export:
the tab becomes `Ordinary` with its new path; a failed one leaves it as it
was. `Retention` is `#[non_exhaustive]`.

## `image` feature (T589)

Image tabs depend on the default-on `image` feature (`ratatui-image`). Without it `Tab::image` is `Option<ImageProtocol>` with `ImageProtocol` an uninhabited enum, so `Tab::is_image` is always false and `Editor::open_image` does not exist; the App shows the capability-missing message when asked to open an image path. `is_image_path` is unconditional so such paths are never opened as text.
