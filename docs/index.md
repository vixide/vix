# Vix™ documentation index

A map of the documentation in this repository. 

## User guides

Highlights:

- [Architecture](architecture/index.md) — workspace layout (App shell + `vix-*`
  member crates), event flow, rendering, theming, i18n, configuration, testing.
- [Keybindings](keybindings/index.md) — every keyboard shortcut and mouse
  gesture, including keymaps.
- [Configuration](configuration/index.md) — settings file, every key.
  · [Command line](cli/index.md) — flags, stdin, `--diff`, `git difftool`/
  `mergetool` integration. · [EditorConfig](editorconfig/index.md) —
  per-project `.editorconfig`.
- [Themes](themes/index.md) · [Internationalization](internationalization/index.md)
  · [Keymaps](keymaps/index.md) · [Menus](menus/index.md)
- [Language Server Protocol](language-server-protocol/index.md) — diagnostics,
  hover, go-to-definition, completion.
- [Debugger](debugger/index.md) — Debug Adapter Protocol: breakpoints with
  conditions, exception filters, attach, stepping, a call stack and variables
  tree, watches, inline values.
- Panels & tools: [Command Palette](command-palette/index.md),
  [File Explorer](file-explorer/index.md), [Find Panel](find/index.md),
  [Outline](outline-panel/index.md), [Git Panel](git-panel/index.md),
  [Calendar](calendar-panel/index.md),
  [Nerd Font Picker](nerd-font-picker/index.md),
  [ASCII Picker](ascii-code-picker/index.md),
  [System Information](system-information-panel/index.md),
  [Markdown Preview](markdown-preview/index.md) (scroll-synced, with a
  table of contents), and more under `docs/`.
- Edit surfaces (Edit → Mode): [Edit SQL](edit-sql/index.md) · [Edit Table](edit-table/index.md) ·
  [Edit Outline](edit-outline/index.md) · [Edit JSON](edit-json/index.md) ·
  [Edit YAML](edit-yaml/index.md) · [Edit Bytes](edit-bytes/index.md).
- [Large File Viewer](large-file-viewer/index.md): view multi-gigabyte files
  read-only without loading them.
- New in 2.0 (released; 2.0.2 is current): [What's new in 2.0](whats-new-2-0/index.md)
  (release notes) · [Launch kit](launch/index.md) (announcement drafts) · [Releasing](release/index.md) ·
  [Remote Editing](remote-editing/index.md) (a
  folder over SSH, experimental) · [Cowork](cowork/index.md) (real-time
  co-editing, opt-in `cowork` build) · [IM](im/index.md) (code-aware chat,
  threads on lines, IRCv3) · [MCP Server](mcp-server/index.md) (`vix --mcp`)
  · [IDE Parity Features](ide-parity/index.md) (Local History, Search
  Everywhere, Refactor, run configurations, …) · [OC](oc/index.md)
  (containers) · [Git Graph](git-graph/index.md) · [Todo Tree](todo-tree/index.md)
  · [Prettier](prettier/index.md) · [FHIR Client](fhir-client/index.md) ·
  [HL7](hl7/index.md).
- Start and switch: [Getting Started](getting-started/index.md) ·
  [Comparison](compare/index.md) · pages for users of
  [Vim](vix-for-vim-users/index.md), [Emacs](vix-for-emacs-users/index.md),
  [Helix](vix-for-helix-users/index.md),
  [VS Code](vix-for-visual-studio-code-users/index.md),
  [IntelliJ](vix-for-intellij-users/index.md), [Zed](vix-for-zed-users/index.md),
  [Atom](vix-for-atom-users/index.md), [Notepad++](vix-for-notepad-plus-plus-users/index.md)
  and others; side-by-side pages for
  [VS Code](compare/vix-vs-visual-studio-code/index.md),
  [Neovim](compare/vix-vs-neovim/index.md) and [Helix](compare/vix-vs-helix/index.md).
- Generators & editing: [Insert](insert/index.md) (UUID, ZID, Markdown, HTML,
  Lorem ipsum, Date/Time) · [Snippets](snippets/index.md) (with tabstops) ·
  [QR Code](qr-code/index.md) ·
  [Multiple Cursors](multiple-cursors/index.md) (select-all-occurrences, column
  selection) · [Macros](macros/index.md) (record, save, replay).
- View: [Zen Mode](zen-mode/index.md) · [Breadcrumb Bar](breadcrumb/index.md) ·
  [Desktop window on BUI](vix-bui/index.md) (the experimental `vix-bui` GUI) ·
  [Desktop window on zgui](vix-zgui/index.md) (the experimental `vix-zgui` GUI).
- AI: [AI Chat Panel](agent-panel/index.md) (conversation with the configurable
  `ai_command` assistant). AI is optional: `ai = "off"` turns it all off.
- [Scripting](scripting/index.md) (Rhai `.rhai` scripts — new palette
  commands, key bindings, buffer transforms, no rebuild).
- DB: [Database Workbench](db/index.md) (SQLite/Postgres/MySQL — connections,
  schema tree, query editor, transactions, history, export).
- Workflow: [Tasks](tasks/index.md) (named `tasks.toml` commands) ·
  [Compare With File](diff-view/index.md) (diff against another file) ·
  [Integrated Terminal](terminal/index.md) (a shell in a panel) ·
  [Switch Project](switch-project/index.md) (re-root at a recent workspace) ·
  [Test Runner](test-runner/index.md) (pass/fail panel) ·
  [Coverage Gutter](coverage/index.md) (visualize an LCOV/Cobertura report).
- Git depth: [Change Gutter Base](gutter-base/index.md) (compare the gutter
  with HEAD, the index, disk or a branch) · [Branch Review](branch-review/index.md)
  (a range as one diff, with saved line comments) ·
  [Interactive Rebase](interactive-rebase/index.md) (and cherry-pick).
- Safety and environment: [Safe Save](safe-save/index.md) (hard links,
  ownership, interrupted saves) · [Project Environment](project-environment/index.md)
  (direnv, mise, venv, gated by trust) · [File Encodings](encoding/index.md).
- [Inline Suggestions](ghost-text/index.md) (dimmed ghost text from an LSP or
  AI source, off by default).
- Markup: [Org](org/index.md) (Org-mode basics — headlines, TODO, export).
- Reference: [Media Types](media-types/index.md) (MIME picker by type/extension).

## Specification — source of truth

Specs are **per crate**: each member crate owns `crates/<crate>/spec/index.md`
(multi-topic crates add `spec/<topic>/index.md` sub-specs). The repo-root
[`spec/`](../spec/) holds only cross-cutting / app-level and build/meta specs.

- Overview: [spec/index](../spec/index/index.md) — goals, dependency crates,
  build/run.
- Core: [menus](../crates/vix-menu/spec/index.md) · [keyboard](../crates/vix-keyboard-shortcut-panel/spec/index.md) ·
  [keymaps](../crates/vix-keymap-model/spec/index.md) · [navigation](../spec/navigation/index.md) ·
  [command-palette](../crates/vix-palette/spec/index.md) ·
  [file-explorer](../crates/vix-fileops/spec/index.md) · [editor](../crates/vix-editor/spec/index.md) ·
  [find-and-replace](../spec/find-and-replace/index.md) · [hover](../crates/vix-lsp/spec/hover/index.md)
- Features: [lsp](../crates/vix-lsp/spec/index.md) ·
  [git-integration](../crates/vix-git/spec/git-integration/index.md) ·
  [spellcheck](../crates/vix-spellcheck/spec/index.md) · [case-change](../crates/vix-case/spec/index.md) ·
  [themes](../crates/vix-theme/spec/index.md) · [localization](../crates/vix-i18n/spec/index.md) ·
  tools under [spec/tools/](../spec/tools/) · [comparisons](../spec/comparisons/index.md)
- Editor actions: one `spec/<action>/index.md` per action under
  [`crates/vix-editor/spec/`](../crates/vix-editor/spec/), catalogued in
  [`crates/vix-editor-core/spec/index.md`](../crates/vix-editor-core/spec/index.md).

## Contributor & agent guidance (`agents/`)

- [AGENTS.md](../AGENTS.md) — entry point: build/test, hard rules, conventions.
- [AI_STATEMENT.md](../AI_STATEMENT.md) — how AI-authored work is disclosed,
  what bar it clears, and what an AI agent is (and isn't) pre-authorized to
  do here without asking first: currently `cargo publish` and judging that a
  specific release is ready, and nothing beyond that.
- [agents/conventions.md](../agents/conventions.md) — coding style and patterns.
- [agents/workflow.md](../agents/workflow.md) — the spec-driven workflow and drift
  audits.
- [agents/share/crate-map.md](../agents/share/crate-map.md) — every module and file.
- [agents/share/glossary.md](../agents/share/glossary.md) — shared terminology.
- [Performance](performance/index.md) — `cargo bench` baselines for the
  per-keystroke and per-frame hot paths, cold start, the Large File Viewer
  benchmark and the binary-size budget.

## For AI tools

- [llms.txt](../llms.txt) / [llms.json](../llms.json): a curated map of the
  repository's most important content, in the [llms.txt](https://llmstxt.org/)
  convention, kept under 40 KB so an LLM can read it without getting bogged
  down. See [`spec/llms-json-and-llms-txt/index.md`](../spec/llms-json-and-llms-txt/index.md).

## Code documentation

The crates are documented inline (the build denies missing docs). The latest
release's documentation is on docs.rs, for example
[vix-editor-core](https://docs.rs/vix-editor-core);
[Crate Layers](reference/crate-layers.md) links every crate. For the source you
have checked out:

```sh
cargo doc --workspace --no-deps --open
```

---

Vix™ and Vix IDE™ are trademarks.
