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

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Node editing (`nodeify`, `append_property`, the file-tags adder), title lookup and date validation use `get`, iterators and `checked_*` instead of slicing and indexing; the title key is matched in any case with the value keeping its casing. No fallbacks are declared. `markdown_links` computes every byte offset with `checked_*` and `get`, stopping (treating the rest as no link) where an offset would overflow, which a `str` cannot reach.
