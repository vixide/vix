# Lessons from Orgamnesia

**Status:** research and advice (2026-12-27). Nothing here is implemented
unless its row says done. The adopted lessons are T1105–T1116 in
[`tasks.md`](../../../../tasks.md#run-orga--lessons-from-orgamnesia-2026-12-27);
the summary is in
[`plan.md`](../../../../plan.md#lessons-from-orgamnesia-assessed-2026-12-27).

*Sources: a clone of
[thomas-louvigne/orgamnesia](https://github.com/thomas-louvigne/orgamnesia) at
`47b80f0` (2026-12-24, version 2.7.2), read as data; nothing from it was built
or run. Repository figures are from the GitHub API on 2026-12-27. What Obsidian
does is from [its help pages](https://github.com/obsidianmd/obsidian-help). Vix
facts are from this repository at `75a5333a`; the three marked **tested** were
reproduced there with a throwaway test. Orgamnesia is GPL-3.0-or-later: ideas
only, no code, text or template.*

## What it is

Orgamnesia calls itself "your personal wiki, in org-mode or Markdown. The
essentials of Obsidian, lighter"
([readme](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/readme.org)). It is the closest project yet to the question
this study was asked: how to give an editor that already knows Org what people
like about Obsidian.

| Topic | Fact |
| --- | --- |
| Front ends | A desktop window (Tauri and Leptos) and a terminal interface (ratatui, `orgamnesia -nw`) over one shared core |
| Notes | `.org` and `.md` files mixed in one folder; no database |
| Size | about 54,300 lines of Rust, 563 tests |
| Age | repository created 2026-09-30; 230 commits, all by one account; 2.7.2 on 2026-12-24 |
| Reach | 28 stars |
| Systems | Linux is "the only system used and tested day to day"; macOS and Windows builds are beta |
| License | GPL-3.0-or-later; the readme says the code is written with AI |

## Vix today, for someone coming from Obsidian

Vix has more of this than its menus suggest, but it is split in two. Org notes
have one half and Markdown notes the other.

| What Obsidian users expect | Org notes in Vix | Markdown notes in Vix |
| --- | --- | --- |
| Complete a note's name after `[[` | Yes, but the link it writes leads nowhere (below) | Only with a language server installed |
| Follow a link | `id:` and `file:` links | Yes, and offers to create a missing note (T1043) |
| Backlinks and unlinked mentions | Yes | Yes, as a list on request (T1043) |
| Backlinks that follow the open note | Yes (Live Backlinks) | No |
| Links follow a renamed note | `id:` links hold; `file:` links break | Yes, previewed and revertible (T1044) |
| Broken links, orphans, duplicate titles | Dead `id:` links only | Yes (T1045) |
| Aliases | Written, never read | Only in a language server's completion |
| Tags across notes | Agenda match on headline tags | Only in a language server's completion |
| Daily note, calendar | Yes | No |
| Note templates | Capture templates | No |
| Preview a link, show an embed | No | Only what a language server shows on hover; the preview pane has no embeds |
| Markup hidden except at the cursor | No | No |
| Graph | A Mermaid diagram of `id:` links | No |

### Three faults found on the way

1. **Org's `[[` completion writes a link that Vix cannot use** (**tested** for
   backlinks and the graph; following was read in the code). Accepting "Dragon"
   writes `[[Dragon]]`. Vix's backlinks list it as *unlinked*, the graph draws
   no edge, and following it only looks for a headline in the same file. Emacs
   reads it the same way. **Insert Node Link** writes the right form,
   `[[id:…][Dragon]]`.
2. **Aliases are write-only** (**tested** for Markdown mentions). **Add Alias**
   writes `:ROAM_ALIASES:` and nothing reads it. In Markdown, a note with
   `aliases: [Drake]` gets no unlinked mention where another note says "Drake".
3. **A file name with a decomposed accent breaks its links** (**tested**). A
   file called `Café.md`, with the accent stored as a separate character, as
   some systems and sync tools do, is reported missing when linked as
   `[[Café]]` typed on a keyboard. The two look identical on screen.

Two more limits matter as notes grow. With Live Backlinks on, every edit reads
every `.org` file in the project again, on the interface thread
(`App::refresh_backlinks_follow`, called from the event loop); on a remote
workspace those reads cross the network. And every Markdown view scans the whole
folder each time it is opened.

## What Orgamnesia does well

1. **One index, updated one page at a time.** It keeps the links in memory both
   ways; saving a page replaces only that page's entries
   ([backlinks.rs](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/backend/src/project/backlinks.rs)). Backlinks, broken
   links, "pages to create" and renames all read it.
2. **Two formats, one set of features.** Links, backlinks, tags and to-dos work
   the same in Org and Markdown, because the rules live in a core without input
   or output that both interfaces call. Its contributor guide says "new logic goes
   here first" and that everything works in both
   ([CLAUDE.md](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/CLAUDE.md)).
3. **A page answers to its other names.** Aliases count in completion, backlinks
   and mentions, whichever format wrote them
   ([aliases.rs](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/core/src/aliases.rs)).
4. **The panels follow the page.** Backlinks, unlinked mentions with a "Link"
   button, tags with counts, and "pages to create" (links to missing pages, most
   wanted first) sit beside the text
   ([features](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/docs/features.org)). One command links every mention.
5. **Its hidden markup keeps its place.** The stars, asterisks and brackets
   become blanks, not nothing, and come back on the cursor's line. Text never
   shifts sideways, and in a terminal it needs no second cursor map.
6. **Lists that are written into the file.** A block between two comment lines
   holds the pages that link here or match a tag search, rewritten on request.
   In Org it is a normal dynamic block, and a small Emacs function fills it with
   the same result. The note stays readable in any editor.
7. **Templates forgive.** `{{title}}`, `{{date:DD/MM/YYYY}}` and `{{time}}` are
   replaced as in Obsidian; an unknown variable is left as written
   ([templates.rs](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/core/src/templates.rs)).
8. **It learned the cost of its own link style.** Its default `[[Page]]` in Org
   files is not followed by Emacs or Orgzly, as its documentation says. Version
   2.6.0 had to add an "org-mode compatible" setting and a command that converts
   a whole project's links ([changelog](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/changelog.org)). Vix's first fault
   above is the same mistake, still small enough to fix cheaply.

## What Vix should adopt

In the order to build them. The first two are faults, so they come first
whatever happens to the rest.

| # | Lesson | Value | Effort | Task |
| - | ------ | ----- | ------ | ---- |
| 1 | Org's `[[` completion writes a link that works, and links already written can be converted | High: the feature misleads today | S | T1105 |
| 2 | Read aliases; treat both spellings of an accent as one | High for anyone with accents or aliases | S | T1106 |
| 3 | One index of notes, updated per file, for Org and Markdown | High: everything below reads it, and typing stops costing a scan | M | T1107 |
| 4 | `[[` completion in Markdown with no server installed | High: the first thing an Obsidian user types | S | T1108 |
| 5 | A Notes panel that follows the open note: backlinks, mentions, links out, notes to create | High: the view people miss most | M | T1109 |
| 6 | Tags: list, count, find, complete | Medium-high | M | T1110 |
| 7 | Preview the link at the cursor; show embeds in the preview pane | Medium | M | T1111 |
| 8 | Daily notes and templates in Markdown | Medium-high: a daily habit | M | T1112 |
| 9 | Read an Obsidian vault's own settings, never write them | Medium: opening a vault just works | S | T1113 |
| 10 | Renaming an Org file updates the `file:` links to it | Medium: Markdown has it | S | T1114 |
| 11 | Trial: markup blanked except on the cursor's line | Unknown until tried | M | T1115 |
| 12 | A "Vix for Obsidian users" page | Medium: none of this is easy to find | S | T1116 |

**Advice.** Do T1105 and T1106 now. Then T1107, T1108 and T1109 together make the
difference between "Vix has some note commands" and "Vix can hold my vault". Stop
there and use it for a week before choosing among the rest.

### How it should fit Vix

- **Extend `vix-roam`; do not add a crate.** It already holds both halves: the
  Org functions in `lib.rs` and `markdown_links` with `Notes` and `Scan`.
- **Keep T1043's rule.** When a Markdown language server handles the file, it
  answers for completion, definition and references. Vix answers when none does,
  as following a link already works.
- **Write only what the format's other programs read:** `[[id:…][Title]]` in Org,
  `[[Note|words]]` in Markdown.
- **Follow Obsidian on aliases.** It writes `[[Dragon|Drake]]`, not `[[Drake]]`, so
  other programs can follow the link
  ([Aliases](https://github.com/obsidianmd/obsidian-help/blob/master/en/Linking%20notes%20and%20files/Aliases.md)).
  Vix is therefore right to report a bare `[[Drake]]` as broken, but should say
  whose alias it is. Orgamnesia resolves it instead; Vix should not.
- **Bulk edits go through the preview and the revert journal** (T1044, T1046).

### Ideas in a pocket, with no task

- **Lists of links written into the note.** Best after T1110; `vix-org` already
  writes one kind of dynamic block, so the Org half has a place to live.
- **Backlinks for AI agents.** A read-only `note_links` tool in `vix --mcp`,
  cheap once T1107 exists. Orgamnesia lists an MCP server as future work.
- **A local graph:** the open note and its neighbors, one or two links away. The
  Notes panel answers most of the same question in text.
- **A guide for agents in a notes folder.** Orgamnesia ships a sample
  ([CLAUDE.template.md](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/docs/CLAUDE.template.md)).
- **Old notes brought back:** a random note exists for Org; "written a year ago
  today" would suit daily notes.

## What Vix should not copy

1. **Its code.** It is GPL-3.0-or-later; Vix's license offers more choices.
2. **`[[Page]]` links in Org files,** for the reason in point 8 above.
3. **Ignoring accents when resolving a link.** It would join `resume` and its
   accented spelling, which are two different words, and its table covers Latin letters only
   ([names.rs](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/core/src/names.rs)). Ignoring them while *searching* a list
   is fine.
4. **A rename that skips what it cannot write.** A page that fails keeps its old
   link and the error goes only to standard error
   ([rename.rs](https://github.com/thomas-louvigne/orgamnesia/blob/47b80f0bc59d099e387a6056ba0442aa7265ce9e/backend/src/project/rename.rs)). Vix shows the plan first
   and can revert it.
5. **A sync service.** Its S3 extension keeps the access keys as plain text in
   `settings.yaml`, as its documentation says. Git and remote editing cover this
   in Vix.
6. **A 3D graph.** It is a beta there, warned as slow on a big project, and its
   own terminal interface shows a list of links instead.
7. **Writing into the folder on opening it.** It adds `.orgzlyignore` by default.
   Vix should create nothing until asked.

## Risks

- **A stale index is worse than a slow scan,** because it is believed. T1107
  must be checked against a full scan after random edits.
- **Two answers for one link,** from the server and from Vix. The rule above
  keeps one owner per file.
- **Breadth.** This is twelve tasks. T1110 to T1116 can each be dropped without
  harm to the ones before.
- **This reading.** I read its readme, features page, changelog, contributor
  guide and the modules linked here, not every file. Its behavior is as its
  documents and code describe it.

## An honest comparison

| Area | Orgamnesia | Vix |
| --- | --- | --- |
| Purpose | A notes app with a terminal and Git | An editor and IDE with note features |
| Org | The common parts: headlines, to-dos, tables, agenda | Much deeper: capture, clocking, column view, formulas, checked against Emacs |
| Org and Markdown notes | Same features in both | Each has a different half |
| Panels beside the note | Backlinks, mentions, tags, to-dos, pages to create | Live Backlinks, Org only |
| Rename | Rewrites links, no preview | Preview and revert; Markdown only |
| Broken links | Marked in the text as you read | Listed on request |
| Bulk change undo | Git, or undo for a project replace | A revert journal that survives a restart |
| Languages, debugger, databases | None | Yes |

Orgamnesia is three months old and does one thing with care. Vix already has the
harder parts: a link parser, safe renames and a health check. What it lacks is
one index under them and one panel over them.
