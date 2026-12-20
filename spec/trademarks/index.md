# Trademarks

Add the trademark symbol ™ to "Vix" and "Vix IDE" at their first occurrence on
major public-facing pages, including `docs/*`, `README.md`, and `index.md`.

At the bottom of each such page, add:

> Vix™ and Vix IDE™ are trademarks.

The root `LICENSE` and `LICENSE-*` files and the license documentation page
(`spec/license`) carry the same marks. The Vix menu's **License** item shows the
license and trademark information in-app.

## Other products' names

A page that names another product as a comparison or a migration source
says, in one line near its end, that those names belong to their owners and
that Vix has no tie to them (T1061):

> <names> are trademarks of their owners; Vix is not affiliated with,
> endorsed by or sponsored by them.

or, for one product, "<name> is a trademark of its owner; Vix is not
affiliated with, endorsed by or sponsored by it". A page that names many
products says "The other products named on this page". The pages:
`docs/compare/` (every page), every `docs/vix-for-*-users` page,
`docs/why-vix`, the root `index.md` (its comparison table), and the specs
`spec/comparisons`, `spec/ide-parity` and `spec/vscode-migration`.
`scripts/check-docs` fails when one of them lacks the line, and checks that
check against pages with and without it. A page that already says something
equivalent in its own words (the site's home page does) keeps its wording.
