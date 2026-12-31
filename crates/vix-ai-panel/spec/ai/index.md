# AI

The **AI** menu runs a configurable command-line assistant on text from the
editor. It defaults to the `claude` CLI, which must then be installed and on
`PATH`, but the command is **not hardcoded**: the `ai_command` setting lets you
point the menu at any assistant CLI (Claude Code, Codex, Mistral, a local
`ollama` model, …).

## Configuration

The `ai_command` setting (see `crates/vix-i18n/spec`/configuration) is a command
template, default `claude -p {prompt}`:

- `{prompt}` is replaced with the action's instruction (e.g.
  `Summarize this text.`).
- The input text is supplied on **stdin**. If the template instead contains
  `{file}`, that placeholder is replaced with the path of a temp file holding the
  input text; otherwise the temp file is redirected to stdin.
- An empty template falls back to the default `claude` invocation.
- **Do not quote the placeholders.** Vix quotes `{prompt}` and `{file}`
  itself (single quotes on Unix, double quotes on Windows), so the text can
  never be read as shell syntax. Wrapping one in quotes of your own, such as
  `"{prompt}"`, would put Vix's quoting inside yours, and inside double
  quotes a shell still expands `$(…)` and backquotes in the text, so quotes
  written directly around a placeholder (`"{prompt}"`, `'{file}'`) are
  dropped before substitution (`vix_settings::unquote_placeholders`). Quotes
  that also hold other text (`"x{prompt}"`) are left alone and are unsafe.

Examples:

| Assistant | `ai_command`                    |
| --------- | ------------------------------- |
| Claude    | `claude -p {prompt}` (default)|
| Codex     | `codex exec {prompt}`         |
| Mistral   | `mistral chat -m {prompt}`    |
| Ollama    | `ollama run llama3 {prompt}`  |

## Turning AI off

AI is optional. The `ai` setting is `"on"` by default; `ai = "off"` in
`config.toml` turns every AI feature off at run time, with no rebuild (T730):

- The **AI** menu disappears from the menu bar (its `Alt+A` mnemonic opens
  nothing), and no `ai.*` command is listed in the command palette.
- Every AI request is refused before it is built: an `ai.*` action reached any
  other way (a keymap binding, a script's `bind_key`), the Git panel's
  generated commit message (`g`), and the DB workbench assistant (`Ctrl+A`).
  Each shows the translated *"AI is off"* warning (`msg.ai_off`) and sends
  nothing. As defense in depth the shared spawn core every request ends in
  (`App::spawn_ai_request`) refuses too, so neither the `ai_command` CLI nor an
  HTTP provider is ever started.
- Any value other than `"on"` (case and surrounding spaces ignored) counts as
  `"off"`, so a typo fails closed.

The setting is read when Vix starts. It is separate from the `ai` Cargo feature
(`spec/cargo-features`), which removes the AI code from a build entirely.

## Commands

| Item      | Prompt                | Input                                  | Output                  |
| --------- | --------------------- | -------------------------------------- | ----------------------- |
| Chat…     | (typed by the user)   | a running conversation + selection seed | **chat panel**         |
| Summarize | `Summarize this text.`| selection, else the whole file         | **new editor tab**      |
| Explain   | `Explain this text.`  | selection, else the whole file         | **new editor tab**      |
| Define    | `Define this text.`   | selection, else the word at/after cursor | **new editor tab**    |
| Annotate  | `Annotate this text.` | selection, else the whole file         | **replaces** the text   |
| Improve   | `Improve this text.`  | selection, else the whole file         | **replaces** the text   |

Annotate, Improve and Edit Selection with Instruction add to the instruction:
"Reply with the resulting text only, with no preamble, explanation or code
fence." An HTTP provider's reply that opens with a `<think>…</think>` block
has it removed, unless the text sent opened with `<think>` itself.

A separator groups the new-tab commands (Summarize / Explain / Define) from the
replace commands (Annotate / Improve). **Chat…** sits above them and opens the
interactive [AI chat panel](../vix-agent-panel/index.md) instead of running a
single canned prompt.

## Input selection

- Summarize, Explain, Annotate, and Improve act on the current **selection**, or
  the **whole file** when nothing is selected.
- **Define** is word-scoped: the selection, else the word under the cursor, else
  the next word when the cursor sits between words — never the whole buffer.

## Output modes

All five commands run the configured assistant in the **background** and capture
its full output; only one AI task runs at a time (a second is declined until the
first finishes, and empty output is treated as a failure).

- **New-tab commands** open the captured output in a new untitled editor tab
  (marked dirty so you are reminded to save it).
- **Replace commands** replace the selected range (or the whole buffer) with the
  output as a single undoable edit.

The host binds edits to the original tab, path and revision when it captures
the input. It checks them on receipt and again before applying a review.
A closed, replaced, edited or locked target leaves the buffer alone and
reports that the edit could not be applied. An unchanged proposal keeps
the no-change status. See
`tui/src/app/ai/cov_r3.rs::delayed_edits_require_the_original_tab_and_revision`
and `tui/src/app/ai/cov_r3.rs::accepting_a_stale_review_keeps_the_users_edit`.

## Stopping a request

**Cancel AI Request** (`ai.cancel`) gives up the request in flight and frees
the slot. A request is also given up after 10 minutes. Either way an assistant
command is killed; a request to a provider is left to end unheard. A command
that fails says why with the end of its error output. Ghost text says a failure
once and sends nothing more until a suggestion is asked for again.

## Late replies

A reply goes only to the place it was asked for. Tabs are checked by revision
(above); the chat panel must still hold the same conversation, the database
workbench the same editor text, and a commit message needs the same repository
and no other prompt open. Otherwise the reply is discarded, and Vix says so.
Tests: `tui/src/app/ai_task.rs`.

## Reviewing AI edits

By default the replace commands (Annotate / Improve) do **not** overwrite the
text immediately. Instead they open a **diff review** of the proposed change and
let you accept or reject it hunk by hunk:

| Key       | Action                                  |
| --------- | --------------------------------------- |
| `↑` / `↓` | Move between change hunks                |
| `Space`   | Toggle the highlighted hunk             |
| `a` / `r` | Accept all / reject all hunks           |
| `Enter`   | Apply the accepted hunks (one undo)     |
| `Esc`     | Discard the whole proposal              |

The diff is computed line-by-line with `similar`; accepted hunks use the new
text, rejected hunks keep the old. Set `ai_diff_review = false` to skip the
review and apply directly (the prior behavior). The review is also skipped, with a
status note, when the assistant proposes no change.

## As implemented in Vix

Pure diff state lives in the `ai_diff` module (`Review`/`Seg`, with unit-tested
hunk toggling and exact reconstruction). The host routes Annotate/Improve through
`AiDest::Diff`, opens the review in `open_ai_diff`, handles keys in `ai_diff_key`,
applies via `ai_diff_apply`, and draws it with `ui::draw_ai_diff`.

## As implemented in Vix

The host expands the `ai_command` template via `Settings::ai_command_line` and
pipes the input text to it (via a temp file) with the shared `spawn_ai` helper,
tracked as an async `AiReplace` task drained by
`poll_ai_replace`. Its `AiDest` decides the result: `NewTab` calls
`new_tab_with_content`; `Replace` calls `apply_ai_replace`. Status keys
(`status.ai_running`/`ai_done`/`ai_failed`/`ai_busy`/`ai_no_input`) report
progress. Actions: `ai.summarize`, `ai.explain`, `ai.define`, `ai.annotate`,
`ai.improve`.
