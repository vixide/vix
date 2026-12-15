# Lessons from Lode

**Status:** research and advice (2026-12-15). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1042–T1047 in
[`tasks.md`](../../../tasks.md#run-lode--lessons-from-lode-2026-12-15) and
the strategic summary is in
[`plan.md`](../../../plan.md#lessons-from-lode-assessed-2026-12-15).

*Sources: a read-only clone of
[lode-notes/lode](https://github.com/lode-notes/lode) at commit `98ea66f`
(2026-12-14, version 1.2.1 beta), read as data (nothing from it was built or
run), and the GitHub API (read-only) for figures. Every file link below is
pinned to that commit. Vix facts are from this repository at `49251271`.
Lode is AGPL-3.0-only: Vix takes ideas from it, never code.*

## What it is

Lode is "an offline editor for Markdown notes": a project is an ordinary
folder of Markdown files and attachments, opened on the desktop or created on
a phone, with editing, search and export that need no account
([README](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/README.md)). It is aimed squarely at people leaving Obsidian
([Move from Obsidian](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/start/obsidian.md)).

| Fact | Evidence |
| --- | --- |
| Repository created 2026-12-12; 30 commits, one author; 15 stars; version 1.2.1 beta | git log, GitHub API |
| AGPL-3.0-only (the plugin SDK is MIT) | [README](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/README.md#license) |
| Tauri 2 and Rust (about 16,700 lines in `src-tauri`) under a Svelte 5, TypeScript and CodeMirror 6 front end | [Cargo.toml](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/src-tauri/Cargo.toml), [package.json](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/package.json) |
| Windows, Linux (`.deb`, Flatpak), Android; macOS and iOS Simulator previews; builds unsigned | [README](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/README.md#downloads) |
| Wiki links to a note, a heading or a block (`[[Note#^id]]`), embeds three levels deep, backlinks with **unlinked mentions** and a one-click "Link mention" | [links](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/notes/links.md) |
| Renaming or moving a note **updates wiki links and relative Markdown links**; a **project health check** lists broken links, and "Repair broken links" previews the affected files before writing | [links](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/notes/links.md#repair-broken-links) |
| Audits: orphan notes, notes with no outgoing links, duplicate titles | [search](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/notes/search.md#start-a-search-from-the-command-palette) |
| **Undo last vault change** reverses the latest project-wide replace, merge, property change, link repair or attachment move, **even after a restart**, and stops if an affected file has changed since | [file recovery](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/notes/file-recovery.md#undo-a-vault-wide-change) |
| A search language: `path:`, `tag:`, `linksto:`, `task-todo:`, `[status:Active OR Draft]`, regex; saved searches, and a `query` block that embeds live results in a note | [search](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/notes/search.md#search-syntax-by-example) |
| Heavy engines (PDF.js, Mermaid) are downloaded on first use and checked against a pinned size and SHA-256 before they run; the build rejects a bundled engine | [on-demand features](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/on-demand-features.md) |
| Optional paid sync with client-side encryption (AES-GCM, Argon2id); the **first-upload approval is bound to the SHA-256 of each selected file**, so a change after review voids it | [Lode Sync](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/lode-sync.md) |
| A contributor guide that maps each kind of task to **the files to start in and the closest check to run**, and says to defer full suites until the change works | [AGENTS.md](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/AGENTS.md), [CONTRIBUTING](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/CONTRIBUTING.md) |
| Local semantic search through Ollama; Bases and Dataview queries; JSON Canvas; flashcards; PDF import with OCR | [search](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/notes/search.md#search-by-meaning-with-a-local-model), [docs index](https://github.com/lode-notes/lode/blob/98ea66fe10f8c531de4fd36c135d98732165c35930823f95fa90a84f4b44f75e/docs/site/src/content/docs/index.md) |

## What it does well

1. **Links are kept true.** Every operation that moves a note or a heading
   carries its links along, and what cannot be fixed automatically is listed
   for repair.
2. **Bulk changes can be taken back**, as a unit and across a restart.
3. **Folder-of-Markdown compatibility.** Nothing proprietary: an Obsidian
   vault opens as it is.
4. **It tells contributors the smallest check that covers their change.**

## Vix today, for Markdown notes

Vix's networked-notes features are built for Org: Org-roam nodes, `[[`
completion, backlinks with linked and unlinked references, dailies and a
graph ([`vix-roam`](../../../crates/vix-roam/spec/index.md)). A Markdown
file gets a preview and templates
([`vix-markdown-preview`](../../../crates/vix-markdown-preview/spec/index.md))
and whatever its language server offers, but **no Markdown server is
built in** (`crates/vix-lsp/src/defaults.rs` lists Rust, Go, Python,
TypeScript, C, Zig, Lua, shell, TOML and YAML), so in a fresh install a
`[[wiki link]]` in a `.md` file is plain text.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| --- | --- | --- | --- | --- | --- |
| 1 | Markdown notes understand their links | No built-in Markdown server; Markdown `[[` links are not completed, followed or counted as backlinks. A server such as markdown-oxide (Rust, written for Obsidian-style vaults) or Marksman gives completion, go to definition, references as backlinks, broken-link diagnostics and heading rename | High: Markdown is the most common notes format | Small | T1042 |
| 2 | What the server does not do: unlinked mentions, create a missing note on follow, `[[Note#^block]]` | `vix-roam` already compiles linked and unlinked references, for Org | Medium | Medium | T1043 |
| 3 | Renaming or moving a note rewrites the links to it, after a preview | `vix-fileops` renames files and moves open buffers along; links are left behind. `vix-edit-plan` has rename operations, but "no source builds them yet" | High for a notes folder | Medium | T1044 |
| 4 | A notes health check: broken links, orphans, duplicate titles | Org has dead-link checks (`org_node_nodeify_extract_and_dead_links`); Markdown has none | Medium | Small | T1045 |
| 5 | Undo the last project-wide change, after a restart too, refusing a file changed since | **Revert Last Multi-File Edit** covers language-server workspace edits only, and only in the running session; Replace in Files and batch renames cannot be reverted | High: the costliest mistakes are the bulk ones | Medium | T1046 |
| 6 | Contributor guide: for each kind of change, where to start and the closest check | `AGENTS.md` and `agents/` describe the full `scripts/check` gate (15–24 minutes); the narrow checks exist but are not mapped | Medium: faster loops for people and agents | Small | T1047 |

### Already in Vix

- **Review bound to content**: Replace in Files writes a target only while it
  still holds the text the preview was computed from (T864), the same idea as
  Lode's hash-bound upload approval.
- **Save conflicts**: a save over a file changed on disk asks to overwrite,
  compare or cancel; clean buffers reload, dirty ones never do.
- **Local History** snapshots on save (T720), hot exit, crash-safe writes,
  and a project trash (`vix-fileops`).
- **Search filters** by include and exclude path in Find in Files.
- **Rich paste as Markdown** (`vix-convert-from-html-into-markdown-tool`)
  and Mermaid diagrams.

## What Vix should not copy

- **Semantic search through Ollama.** Vix never runs or calls Ollama.
- **A paid hosted sync service.** Out of scope; Vix has Git, remote editing
  and Cowork.
- **Bases, Dataview, JSON Canvas and flashcards.** Breadth before the core
  notes flow works; revisit after T1042–T1046.
- **Engines downloaded at run time.** Vix ships what it runs; where it ever
  must fetch one, Lode's pinned size and SHA-256 check is the pattern to
  follow (recorded, no task).
- **A WebView front end** and a JavaScript plugin runtime: Vix draws cells
  and has its own scripting.
- **Any code**: Lode is AGPL-3.0-only and Vix is not.

## Risks

- **Link rewriting edits files the user did not open.** T1044 goes through
  the same preview and `EditPlan` apply path as Replace in Files, and T1046
  makes it revertible.
- **Two sources of truth for links** (the server and Vix's own scan). T1043
  builds only what the server lacks and is skipped when it covers it.
- **A persisted revert journal holds file contents.** T1046 keeps it under
  the project's state folder with the same permissions as Local History and
  a size cap.

## An honest comparison

Lode is three days old in public, one author, and already careful about the
things that lose notes: links that break on rename and bulk edits that cannot
be undone. Vix is a much broader editor whose notes features grew up around
Org. The lesson is to give Markdown the same care: a language server first,
then links that follow renames, then an undo for every bulk change.
