# Roam

Org-roam: networked, Zettelkasten-style note-taking over a directory of Org
files (<https://www.orgroam.com/>).

A *node* is an `.org` file carrying an `:ID:` property and a `#+title:`. Nodes
link to one another with `[[id:<id>][Title]]` links; the set of nodes and
links forms a graph. This module is the pure, testable core: parsing a node's
title/id, building new node and daily-note skeletons, editing the file-level
property drawer and `#+filetags:`, and compiling cross-node views (backlinks,
a Mermaid graph, and a node index). The host (`app`) wires these to the
Org → Roam menu, prompting for input and reading/writing the files.

All functions are pure so they can be unit-tested without a live editor or a
filesystem.

## Sub-specs

- [dailies-calendar](dailies-calendar/index.md)
- [live-backlinks](live-backlinks/index.md)
- [wiki-link-completion](wiki-link-completion/index.md)

## Org node links and repair (T1105)

`vix_roam::org_links` indexes `.org` nodes (both `:ID:`-bearing Roam nodes and
plain `.org` files by `#+title:` or file stem) for `[[` completion and link
repair. Completion writes `[[id:<id>][Title]]` when the target has an `:ID:`
and `[[file:<relative-path>][Title]]` otherwise; `dead_links` also reports
bare `[[Title]]` links that match a node and no headline of their own file,
and **Org → Roam → Fix Bare Title Links…** (`node.fix_links`) rewrites them
through the Replace in Files preview so they can be reviewed and reverted as
one change. See [wiki-link-completion](wiki-link-completion/index.md).

## Markdown links

`vix_roam::markdown_links` (T1044) is the pure core for Markdown notes'
links, shared by link updates on rename and the note views that follow
(backlinks, unlinked mentions, broken links and orphans: T1043, T1045).

**Finding links.** `links(text)` returns every link with its byte ranges
(`Link::range`, the whole link; `Link::target`, the target as written
without fragment or label, which is what a rewrite replaces), its kind
(`Wiki`, `Embed` or `Inline`), its resolved-form `path`, its `fragment`
(heading or `^block`) and its `label`:

- wiki links `[[Name]]`, `[[Name#Heading]]`, `[[Name#^block]]`,
  `[[Name|label]]` (in a table `[[Name\|label]]`) and embeds `![[Name]]`;
- inline links: `[text]` then a destination in parentheses such as
  `(path.md)` or `(path.md#fragment)`, images (`![alt]` then one), an
  `<angle bracketed>` destination and an optional title; the path is
  percent-decoded.

Code spans (on one line) and fenced code blocks (three or more backticks or
tildes, indented up to three spaces, closed by a run at least as long) hold
no links, and `\[` starts none. Indented code blocks are not recognized, so
an indented list item's links are links. Reference-style link definitions are
not links here.

**Resolving.** `Notes::new(root, files)` keeps the Markdown files (`.md`,
`.markdown`, any case) under `root`. `Notes::resolve(from, link)` follows
Obsidian's rules: a wiki link names a file stem anywhere in the project,
compared without regard to case, the shortest path winning (fewest folders,
then shortest, then by name); a target with a `/` is a path from the root,
or the end of one; a written `.md` is allowed. An inline link is a path
relative to the linking note's folder (from the root when it starts with
`/`), `.` and `..` applied, the exact path first, else one differing only
in case (case-insensitive file systems); a URL, a `mailto:`, a same-file
`#fragment`, a non-Markdown file or a path leaving the root resolves to
nothing.

**Rewriting for moves.** `Relink::new(&notes, moves)` takes the notes as
they were and the moves (files or folders, from and to); `Relink::edits(file,
text)` gives the `LinkEdit`s (`range`, `text`) a note needs so each link
that resolved still points at the same note, `Relink::moved` where a path
ends up, `Relink::after` the notes after the moves, and `apply_edits` the
new text (`None` for overlapping or misplaced edits). A link that still
resolves to the right note after the moves is left alone (so a case-only
rename keeps `[[idea]]`), and so is a broken one. A wiki link keeps its
style: a bare name stays bare while no other note has that stem, else it
becomes the path from the root without extension; an extension written
stays written. An inline link's path is recomputed from the folder the
linking note ends up in (a moved note's own links too), from the root when
it started with `/`, keeping a leading `./`, percent-encoding what a bare
destination cannot hold (`<…>` keeps spaces). Fragments, labels and titles
are never touched.

Tests: `crates/vix-roam/src/markdown_links/tests.rs` (wiki and inline parts, code spans and
fences, resolution by stem and path, case-insensitive matches, aliases,
headings and block references kept, a case-only rename, a target in another
folder, a name collision forcing a path-style link, relative links from
several folders, a moved note's own links, a folder move, encoding).

## Markdown notes

`vix_roam::markdown_links::notes` (T1043, T1045) builds the note views over
one scan of the project's Markdown files. `Scan::new(&notes, texts)` reads
each note's text (the App passes an unsaved tab's buffer, else the file, as
for link updates, walking the project with the file index's rules) and
resolves its links with `Notes::resolve`.

**Titles.** `title(path, text)` is the front matter's `title:` (quotes
dropped), else the first level-one ATX heading outside fenced code, else
the file stem.

**Fragments.** `fragment_line(text, fragment)` is the line a link's fragment
names: for `^id` the line ending in ` ^id` or holding only `^id` (Obsidian's
block references); otherwise the heading whose text matches without regard
to case, or whose slug does (lower case, blanks as `-`, punctuation other
than `-` and `_` dropped: `#plans--goals` names `## Plans & Goals`); of a
nested `A#B` the last part.

**Health check** (T1045). `Scan::issues()` lists, in this order and each by
path and place:

- broken links: a wiki link or embed whose target is no note (a target
  naming an attachment such as `.png` or `.pdf` is not checked), or an inline
  link to a `.md` path that resolves to nothing (URLs, `mailto:` and links
  to other files are not checked);
- missing fragments: a link to a note that exists, with a heading or
  `^block` the note lacks, and `[[#Heading]]` or `[text](#heading)` naming
  none in its own note;
- orphans: a note with no link resolving to another note and none from
  another note to it;
- duplicate titles: every note whose title another note has too, compared
  without regard to case, with the count.

Links in code spans and fenced code are not links (as for
`markdown_links::links`), and front matter is not prose.

**What the server lacks** (T1043). Markdown notes get completion,
definition and references from the built-in language server (T1042,
markdown-oxide by default, else Marksman). Of the three things a notes app
adds, this is what each server does, as their public documentation
describes them; *verify against the installed server* when one is
installed, since neither was installed when this was written:

| Feature | markdown-oxide | Marksman | Vix |
| ------- | -------------- | -------- | --- |
| Unlinked mentions, with "link this mention" | Not offered (its references are linked ones only) | Not offered | **Built**: Note Backlinks lists them, Link This Mention links one |
| Following a link to a missing note creates it | Not on follow: a code action creates the file of an unresolved link | Not on follow (it reports the broken link; a create-file code action is not documented) | **Built**: Go to Definition on the link offers to create it (prompt, writable project) |
| `[[Note#^block-id]]` links | **Covered**: block references complete and resolve | Not offered (headings only) | Not rebuilt; Vix's own follow (used when no server handles the file) lands on the `^id` line, the same lookup as a heading |

What Vix builds works without any server and reuses the scan below and
the linked/unlinked split of the Org-roam backlinks compiler (`backlinks`).

**Backlinks** (T1043). `Scan::linked(target)` is every link in another note
that resolves to `target`; `Scan::unlinked(target)` every whole-word
occurrence, without regard to case, of its title or file stem (each of
three characters or more) in another note's prose: not in front matter,
fenced code, code spans or a link (a link's own text included), the longer
name winning where two overlap. **Tools → Notes → Note Backlinks**
(`notes.backlinks`) lists for the active `.md` note the linked references,
then the unlinked ones, in the static results list (Enter opens the place).

**Link this mention** (T1043). `Scan::names()` pairs each note's title and
stem with the wiki target that names it (the stem, or the path from the
root without extension when another note shares the stem, as link updates
write it); `mention_at(text, at, names)` is the edit that turns the mention
under (or just before) the byte `at` into `[[target]]`, or
`[[target|words]]` when written otherwise. **Tools → Notes → Link This
Mention** (`notes.link_mention`) applies it to the active note at the cursor
as one undoable edit; a read-only buffer refuses.

**Following a link** (T1043). Go to Definition (`nav.goto_definition`) in a
`.md` note first takes the link under the cursor (`link_at`): a fragment
only (`[[#Heading]]`, `[x](#heading)`) jumps in the note; a link that
resolves is left to the language server when one handles the file, else
Vix opens the note at the line of its heading or `^block`
(`fragment_line`); a link to a note that does not exist
(`new_note_path`: a wiki target from the root, `.md` added; an inline path
from the linking note's folder; never outside the root, never for a URL or
an attachment) opens a prompt seeded with that path. Enter creates the
note with a level-one heading naming it (`new_note_text`) and opens it;
Escape creates nothing. Where the place is not writable (a
`read_only_paths` pattern matches, or the nearest existing folder is
read-only) the status line says so and nothing is asked. Anything else (no
link, a URL) goes on to the server or the keyword search.
`tui/src/app/note_links/follow.rs`, `tui/src/app/note_links/backlinks.rs`.

**In the App.** **Tools → Notes → Notes Health Check** (`notes.health_check`,
also in the command palette as every menu leaf is) shows the issues in the
static results list (`path:line: message`) where Enter opens the source at
the link's line and column (an orphan or a duplicate title at the note's
first line). A project with no problems, or with no Markdown files, says so
on the status line. `tui/src/app/note_links/health.rs`.

Tests: `crates/vix-roam/src/markdown_links/notes/tests.rs` (a fixture
folder of notes: titles, fragments, each kind of issue, linked and unlinked
references, linking a mention, the note to create),
`tui/src/app/note_links/backlinks/tests.rs` (a fixture folder on disk:
backlinks then Enter and Link This Mention; following to a heading, a
block and the same note; creating a missing note; a read-only place;
Escape) and
`tui/src/app/note_links/health/tests.rs` (a fixture folder on disk: the
list, its order and messages, Enter opening the source, a healthy project,
a project without notes).

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Node editing (`nodeify`, `append_property`, the file-tags adder), title lookup and date validation use `get`, iterators and `checked_*` instead of slicing and indexing; the title key is matched in any case with the value keeping its casing. No fallbacks are declared. `markdown_links` computes every byte offset with `checked_*` and `get`, stopping (treating the rest as no link) where an offset would overflow, which a `str` cannot reach.
