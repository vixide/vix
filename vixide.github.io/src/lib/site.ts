// Facts about Vix that more than one part of the site states, kept in one
// place so they cannot drift: the home page's description, the current
// release, and the URLs the Schema.org JSON-LD (src/lib/jsonld.ts) links.
// No imports, so scripts/check-jsonld.js can load this file with plain Node.

/** The public site. */
export const siteUrl = 'https://vixide.github.io/';

/** The mdBook build of the main repo's docs/. */
export const docsUrl = 'https://vixide.github.io/vix/';

/** The main repository. */
export const repoUrl = 'https://github.com/vixide/vix';

/** The home page's description (its `+page.ts`), also the software's. */
export const homeDescription =
  'Vix is a terminal text editor and IDE written in Rust, with familiar Ctrl/Cmd keys and a menu bar, plus built-in LSP, a debugger, Git and Jujutsu, Org mode, a database workbench, and an integrated terminal.';

/**
 * The latest released version and its date, from the main repo's
 * CHANGELOG.md ("## [3.5.1] - 2026-12-24"). Must equal the version the home
 * page calls current; scripts/check-jsonld.js checks both.
 */
export const currentRelease = { version: '3.5.1', date: '2026-12-24' } as const;

/** The 15 languages the Vix interface is fully translated into. */
export const uiLanguages = [
  'ar', 'bn', 'cy', 'de', 'en', 'es', 'fr', 'ga', 'gd', 'hi', 'ja', 'pl', 'pt', 'ru', 'zh'
] as const;
