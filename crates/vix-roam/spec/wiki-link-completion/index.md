# Wiki-Link Completion

Triggered by typing `[[` in an Org buffer.

## Link form written and why

In Org mode, a bare `[[Title]]` link is an internal fuzzy link to a headline or
target in the **same file** — Org does not resolve it to another note, Vix
cannot follow it to another file, backlinks treat it as an unlinked mention,
and the Roam graph draws no edge for it.

Accepting a node from `[[` completion therefore writes:

- `[[id:<id>][Title]]` when the target `.org` node has an `:ID:` property
  (the same stable form **Org → Roam → Insert Node Link** writes, so renaming
  or moving the file does not break the link);
- `[[file:<relative-path>][Title]]` (relative to the current `.org` file's
  directory, or from the workspace root for an unsaved buffer) when the target
  `.org` file has a `#+title:` (or file stem) but no `:ID:` property yet.

When bracket auto-pairing has already placed `]]` immediately after the
cursor, accepting a completion inserts `id:<id>][Title` (or
`file:<rel>][Title`) and uses up the existing `]]` instead of doubling it.
When auto-pairing did not add `]]`, completion appends `]]` itself.

When two or more nodes share the same title, the completion list disambiguates
them by appending each node's workspace-relative path (`Title (sub/note.org)`),
while still inserting the node's clean title as the link description.

## Repairing legacy bare `[[Title]]` links

- **Org → Roam → List Dead Links** (`node.dead_links`) lists broken `id:` links
  and also lists every bare `[[Title]]` link whose target matches an Org node
  title and no headline in its own file, showing the replacement `id:` or
  `file:` target.
- **Org → Roam → Fix Bare Title Links…** (`node.fix_links`) collects those
  rewrites across the workspace's `.org` files and opens them in the standard
  Replace in Files preview (`ReplaceConfirm` / `ReplaceReview`), so the user
  can review and apply them together and revert them as one change.
- Following an internal link (`org.link.follow`) prefers a headline whose text
  is equal to the target over a headline that merely contains it as a
  substring.

## Implementation and tests

- Pure core: `crates/vix-roam/src/org_links.rs` (`org_nodes`,
  `node_link_target`, `org_link_insertion`, `bare_title_links`,
  `rewrite_bare_title_links`, unit-tested in the same module) and
  `crates/vix-roam/src/lib.rs::dead_links`.
- App wiring: `tui/src/app/roam/completion.rs::open_node_link_completion`,
  `tui/src/app/roam/completion.rs::node_fix_title_links`,
  `tui/src/app/org/follow_link.rs::org_follow_link`.
- Tests:
  `tui/src/app/roam/completion.rs::org_wiki_completion_writes_id_or_file_link_without_doubling_brackets`,
  `tui/src/app/roam/completion.rs::duplicate_node_titles_are_distinguished_in_completion`,
  `tui/src/app/roam/completion.rs::follow_link_prefers_exact_headline_over_substring_match`,
  `tui/src/app/roam/completion.rs::fix_title_links_previews_rewrites_and_reverts_as_one_change`.

See `crates/vix-org/spec/index.md`, `crates/vix-roam/spec/index.md`, and
`spec/index/index.md`.
