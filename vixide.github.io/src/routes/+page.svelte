<script lang="ts">
  import { Card } from '@lilydesignsystem/svelte-headless';
  import CopyCommand from '#lib/CopyCommand.svelte';
  import InstallTabs from '#lib/InstallTabs.svelte';
  import DemoFigure from '#lib/DemoFigure.svelte';
  import { menuDemos } from '#lib/demos.ts';
  import Rich from '#lib/Rich.svelte';
  import { t } from '#lib/i18n/index.svelte.ts';

  const docs = 'https://vixide.github.io/vix/';

  // Short demo recordings, rendered from the main repo's docs/demos/*.tape
  // VHS scripts against its demo workspace and copied here verbatim.
  // The story sections: each pairs one of the main repo's recordings with
  // a headline, a short paragraph and three plain facts, every one of them
  // already stated on the features page or in the changelog. `unreleased`
  // labels a story whose feature is not in the latest release.
  const stories = [
    {
      n: '01',
      label: 'Familiar',
      file: 'palette',
      title: 'Ctrl+S saves. Ctrl+P finds everything.',
      text: 'There are no modes to learn and no config project to build first. A real menu bar shows what exists, and F1 lists every shortcut in your keymap.',
      points: ['Command palette and fuzzy file finder', 'Fourteen keymaps, including Vim, Emacs, VS Code and IntelliJ, switch live', 'The whole interface in 15 languages'],
      href: '/features/#keys',
      alt: 'Vix demo, command palette: fuzzy-find files, then switch to command mode with >.'
    },
    {
      n: '02',
      label: 'Editing',
      file: 'multi-cursor',
      title: 'Change every occurrence at once.',
      text: 'Select a word, add the next match and edit them all. Language servers, Tree-sitter highlighting and a debugger are in the box, so there is nothing to assemble.',
      points: ['Multiple cursors and keyboard macros', 'Find and replace in the file or across the workspace', 'Language servers and a debugger built in'],
      href: '/features/#code',
      alt: 'Vix demo, multiple cursors: select every occurrence of a word and edit them all at once.'
    },
    {
      n: '03',
      label: 'Git and Jujutsu',
      file: 'git-hunks',
      title: 'Stage one hunk, not the whole file.',
      text: 'Review and commit without leaving the editor, in Git or in Jujutsu, with a full menu for each.',
      points: ['Stage or revert one hunk at a time', 'Blame a line and browse the commit graph', 'Resolve merge conflicts in place'],
      href: '/features/#code',
      alt: 'Vix demo, Git hunk staging: stage two changes in one file, one hunk at a time.'
    },
    {
      n: '04',
      label: 'Data',
      file: 'db-workbench',
      title: 'A database client beside your code.',
      text: 'Connect to a database, run a query and read the results grid in the same window as the file that wrote it.',
      points: ['SQLite, PostgreSQL and MySQL, opened read-only', 'An HTTP client for .http files', 'Docker, Podman and nerdctl from one menu'],
      href: '/features/#data',
      alt: 'Vix demo, database workbench: connect to a SQLite file, run a join, read the results grid.'
    },
    {
      n: '05',
      label: 'Agents',
      file: 'ai-agents',
      title: 'Bring Claude Code and Codex.',
      text: 'Ask your installed Claude Code about the code, then let Codex fix it after you allow its edit. This is an opt-in build feature and is not released yet; a switch turns AI off completely.',
      points: ['Your own agent CLIs and accounts', 'An MCP server mode for other tools', 'Edits from agents are reviewed before they are written'],
      href: '/features/#new',
      unreleased: true,
      alt: 'Vix demo, Claude Code and Codex: ask Claude Code about the code, then let Codex fix it after you allow its edit.'
    }
  ];

  // One line per feature, for the ribbon under the hero; each is built in
  // (an opt-in build feature where the page says so elsewhere).
  const ribbon = [
    'Command palette', 'Multiple cursors', 'Language servers', 'Debugger', 'Tree-sitter highlighting',
    'Git hunks', 'Jujutsu', 'Org mode', 'Org-roam', 'Database workbench', 'HTTP client',
    'Integrated terminal', 'SSH remote editing', 'Large File Viewer', 'Fourteen keymaps', 'Vi keymap',
    'Local History', 'Search Everywhere', 'Refactor menu', 'Run configurations', 'Peek Definition',
    'CodeLens', 'Containers', 'MCP server', 'Keyboard macros', 'Spreadsheet view', 'JSON view',
    'Hex view', 'Rhai scripts', 'Themes', '15 languages', 'Eight front ends'
  ];

  // Facts the page already states, as numbers; the performance figure is
  // the one in the main repo's docs/performance/index.md with its machine.
  const numbers = [
    { value: '8', label: 'front ends: a terminal app and seven native windows' },
    { value: '14', label: 'keymaps that switch live' },
    { value: '15', label: 'interface languages' },
    { value: '0', label: 'lines of unsafe Rust' },
    { value: '< 1 ms', label: 'to the first screen of a 4 GiB log, in under 5 MiB (Apple M4 Max, warm cache)' }
  ];

  // The eight front ends, vix-tui first, then alphabetically: the same
  // two sentences as the main repo's README ("TUI & GUI capabilities").
  // `brew` is whether the vixide/tap Homebrew tap has a cask for it.
  const frontends = [
    { name: 'vix-tui', brew: true, what: 'The terminal editor, the vix command, and the App every other front end wraps.', why: 'Start here for the most complete and most tested Vix: it runs in any terminal on macOS, Windows and Linux, over SSH and inside tmux.' },
    { name: 'vix-bui', brew: false, what: 'Vix in a native window drawn by BUI, Blender’s user-interface toolkit used as a library.', why: 'Try it if you like Blender’s dense, flat look; it is GPL-3.0-only and needs CMake to build.' },
    { name: 'vix-egui', brew: true, what: 'Vix in a native window drawn by egui through eframe, an immediate-mode GUI.', why: 'Try it for the simplest GPU front end, with input-method typing and a native macOS menu bar.' },
    { name: 'vix-gpui', brew: true, what: 'Vix in a native window on GPUI, the GPU framework behind the Zed editor.', why: 'Try it for the operating system’s own text rendering and a native menu bar on macOS, Windows and Linux.' },
    { name: 'vix-gtk4', brew: false, what: 'Vix in a GTK 4 window, with text drawn by Pango and Cairo.', why: 'Try it on a GNOME or other GTK desktop, where it fits in natively with full input-method support; it needs GTK 4 installed.' },
    { name: 'vix-iced', brew: true, what: 'Vix in a native window on iced, an Elm-style Rust GUI library.', why: 'Try it for advanced text shaping and per-glyph font fallback that handle mixed scripts well.' },
    { name: 'vix-slint', brew: true, what: 'Vix in a native window on Slint, a declarative UI toolkit drawn with OpenGL.', why: 'Try it for native menu bars on macOS and Windows; it is GPL-3.0-only.' },
    { name: 'vix-zgui', brew: true, what: 'Vix in a native window on zgui, a reactive Rust GUI with CSS styling and a wgpu renderer.', why: 'Try it for the newest front end, with text shaped by parley; it is a first version.' }
  ];

  // On main since the latest release, from CHANGELOG.md's [Unreleased]
  // section; labelled as not released (index.md, "Audience and content").
  // Empty this list when a release ships them.
  const newIn33 = [
    { title: 'Missing tools named', text: 'when git, jj, ssh, a container engine, your shell, a Jupyter kernel or a language server you configured is not installed, the message says which one and, for the menus’ tools, where to get it; Git actions no longer say “not a Git repository” when it is git that is missing.' },
    { title: 'Find and replace', text: 'Query Replace no longer loops on empty matches such as $, Replace All leaves a file with nothing to replace unmodified, and Replace in Files finds matches added on disk to an open file.' },
    { title: 'Long Markdown paragraphs', text: 'a file that is one paragraph of thousands of lines redraws in milliseconds after each key, not hundreds.' },
    { title: 'No more stuck commands', text: 'a task whose output is not UTF-8 no longer hangs once it prints more; a key helper, the Azure CLI or Hunspell that stops answering is stopped; and cancelling a remote search stops it at once.' },
    { title: 'Repeating Org tasks', text: 'marking a task with a repeater such as +1w, ++1m or .+1d done moves its scheduled and deadline dates on and sets it back to TODO, recording the repeat, as Org does; it used to stay DONE.' },
    { title: 'Works beside Emacs', text: 'saving a file Emacs is editing asks first and says who holds its lock; Org commands that write another file, such as archiving and capture, leave a file Emacs has locked alone; Vix never creates or removes an Emacs lock.' },
    { title: 'Long sessions stay fast', text: 'typing after an undo no longer slows once the undo history is full, the Messages panel draws only the messages on screen however many a session collects, and a click there picks the message under the pointer after the list scrolls.' },
    { title: 'Your keymap’s keys', text: 'the welcome screen and hints name the keys of the keymap you chose (Ctrl+X Ctrl+F to open a file in Emacs, SPC f f in Spacemacs), or the menu item where it has none, instead of one keymap’s keys everywhere.' }
  ];

  // On main since 3.3.0, from the changelog's [Unreleased] section.
  const notReleased = [
    { title: 'Org settings as in Emacs', text: 'org_todo_keywords sets the TODO keywords of every file without a #+TODO: line, and org_log_done and org_log_into_drawer stamp CLOSED: and keep state changes in a :LOGBOOK: drawer; a file’s own lines still win.' },
    { title: 'Agenda keys named', text: 'the Org agenda’s status line lists its keys: d, w and m for a day, week or month, f and b to move, . for today and t to change a task’s state.' },
    { title: 'Sparse tree by tags', text: 'Org → Show/Hide → Sparse Tree by Tags… keeps only the headlines tagged as you ask, such as +work-boss, and folds the rest, as Org’s C-c / m does.' },
    { title: 'Time zones up to date', text: 'the clock’s zones follow tzdata 2026f: Vancouver, Edmonton, Inuvik and Winnipeg keep daylight time all year from 1 November 2026, and Casablanca is on UTC+00:00.' },
    { title: 'Undo a word, not a letter', text: 'characters typed in a row are one undo step until a space, a newline, a caret move or a pause (the undo_pause_ms setting, 1 s by default), with one caret or several; Backspace runs too.' },
    { title: 'MCP clients suggest edits', text: 'vix --mcp --mcp-suggest lets an agent propose an edit that opens in Vix for review, hunk by hunk; nothing is written until you accept it.' },
    { title: 'Orphaned review comments', text: 'a code review comment whose code is gone from the diff is listed and exported as orphaned, apart from one whose line only changed.' }
  ];

  // Their copy is in the message catalog (who.N.heading / who.N.text).
  const audiences = [1, 2, 3, 4] as const;

  // Built into a stock install, with no plugin or extension. `✓` built
  // in, `-` not built in (a plugin or extension may exist), `partial`
  // limited (see the small print). The docs' comparison page has the
  // footnoted version for the first columns, Fresh and ttt included.
  const compareEditors = ['Vix', 'Vim', 'Emacs', 'Neovim', 'Helix', 'VS Code', 'Zed', 'Fresh', 'ttt'];
  const compareRows: { feature: string; marks: string[] }[] = [
    { feature: 'Runs in a terminal', marks: ['✓', '✓', '✓', '✓', '✓', '-', '-', '✓', '✓'] },
    { feature: 'Native desktop window', marks: ['✓', '✓', '✓', '-', '-', '✓', '✓', '✓', '-'] },
    { feature: 'Common shortcuts by default (Ctrl+S, Ctrl+C, Ctrl+V)', marks: ['✓', '-', '-', '-', '-', '✓', '✓', '✓', '✓'] },
    { feature: 'Menu bar', marks: ['✓', '-', '✓', '-', '-', '✓', '✓', '✓', '✓'] },
    { feature: 'Command palette and fuzzy file finder', marks: ['✓', '-', 'partial', '-', '✓', '✓', '✓', '✓', '✓'] },
    { feature: 'Multiple cursors', marks: ['✓', '-', '-', '-', '✓', '✓', '✓', '✓', '✓'] },
    { feature: 'Language servers (LSP)', marks: ['✓', '-', '✓', '✓', '✓', 'partial', '✓', '✓', '✓'] },
    { feature: 'Debugger (DAP)', marks: ['✓', '-', '-', '-', '✓', '✓', '✓', '-', '-'] },
    { feature: 'Tree-sitter highlighting', marks: ['✓', '-', 'partial', '✓', '✓', '-', '✓', '✓', '-'] },
    { feature: 'Integrated terminal', marks: ['✓', '✓', '✓', '✓', '-', '✓', '✓', '✓', '✓'] },
    { feature: 'Git client', marks: ['✓', '-', 'partial', '-', 'partial', '✓', '✓', 'partial', '✓'] },
    { feature: 'Jujutsu client', marks: ['✓', '-', '-', '-', '-', '-', '-', '-', '-'] },
    { feature: 'Remote editing over SSH', marks: ['✓', '✓', '✓', '✓', '-', '-', '✓', 'partial', '-'] },
    { feature: 'Database workbench', marks: ['✓', '-', 'partial', '-', '-', '-', '-', '-', '-'] },
    { feature: 'HTTP client for .http files', marks: ['✓', '-', '-', '-', '-', '-', '-', '-', '-'] },
    { feature: 'Org mode', marks: ['✓', '-', '✓', '-', '-', '-', '-', '-', '-'] },
    { feature: 'Themes built in', marks: ['✓', '✓', '✓', '✓', '✓', '✓', '✓', '✓', '✓'] },
    { feature: 'Interface in many languages', marks: ['✓', '✓', '-', '✓', '-', '-', '-', '✓', '-'] }
  ];

  // Their copy is in the message catalog (faq.N.q / faq.N.a).
  const faq = [1, 2, 3, 4] as const;

  // The docs' for-*-users guides, in the main repo's docs/.
  const comingFrom = [
    { slug: 'vix-for-vim-users', name: 'Vim' },
    { slug: 'vix-for-emacs-users', name: 'Emacs' },
    { slug: 'vix-for-visual-studio-code-users', name: 'VS Code' },
    { slug: 'vix-for-helix-users', name: 'Helix' },
    { slug: 'vix-for-spacemacs-users', name: 'Spacemacs' },
    { slug: 'vix-for-intellij-users', name: 'IntelliJ' },
    { slug: 'vix-for-eclipse-users', name: 'Eclipse' },
    { slug: 'vix-for-sublime-users', name: 'Sublime' },
    { slug: 'vix-for-zed-users', name: 'Zed' }
  ];
</script>

<section class="site-hero" aria-labelledby="hero-heading">
  <p class="site-hero-kicker"><span>Free &amp; open source</span><span>3.3.0</span><span>macOS · Linux · Windows</span></p>
  <h1 id="hero-heading">{t('hero.title')}</h1>
  <p class="site-hero-tagline"><Rich text={t('hero.tagline')} /></p>
  <div class="site-hero-install">
    <InstallTabs />
    <p class="site-hero-install-note"><Rich text={t('hero.installNote')} href="/install/" /></p>
  </div>
  <div class="button-row">
    <a class="button button-primary" href="/install/">{t('hero.install')}</a>
    <a class="button button-secondary" href="/features/">{t('hero.features')}</a>
    <a class="button button-secondary" href="https://github.com/vixide/vix">GitHub</a>
  </div>
</section>

<figure class="screenshot">
  <img
    src="/assets/demos/overview.gif"
    width="1171"
    height="784"
    alt="Vix in a terminal: a menu bar across the top (Vix, File, Edit, View, Go, Run, AI, DB, JJ, Git, Org, Project, Tools, Help), a file explorer on the left, an editor tab in the middle, a messages panel on the right, an output panel below, and a status bar with the Git branch, encoding and cursor position."
  />
  <figcaption>Opening, editing, saving and searching in a demo workspace.</figcaption>
</figure>

<div class="ribbon" aria-label="Some of what is built in">
  <ul class="ribbon-track">
    {#each ribbon as item (item)}<li>{item}</li>{/each}
    {#each ribbon as item (item)}<li class="ribbon-copy" aria-hidden="true">{item}</li>{/each}
  </ul>
</div>

<ul class="numbers" aria-label="Vix in numbers">
  {#each numbers as n (n.label)}
    <li><strong>{n.value}</strong><span>{n.label}</span></li>
  {/each}
</ul>

<section class="section" aria-labelledby="why-heading">
  <header class="section-heading">
    <h2 id="why-heading">Why developers pick Vix</h2>
  </header>

  <div class="card-grid">
    <Card heading="Productive in the first minute" href="/features/#keys">
      <p class="card-description">
        No modes, no config project. <kbd>Ctrl+S</kbd> saves, a real menu bar
        shows what exists, and <kbd>F1</kbd> lists every shortcut. Prefer Vim,
        Emacs, VS Code or IntelliJ keys? Fourteen keymaps switch live.
      </p>
    </Card>
    <Card heading="An IDE, not a kit to assemble" href="/features/#code">
      <p class="card-description">
        Language servers, a debugger, Tree-sitter highlighting, a test runner,
        tasks and an integrated terminal come in the box, so there are no
        plugins to choose, install or keep working.
      </p>
    </Card>
    <Card heading="Git and Jujutsu without leaving the file" href="/features/#code">
      <p class="card-description">
        Stage or revert one hunk at a time, blame a line, browse the commit
        graph and resolve merge conflicts in place, with a full Jujutsu menu
        beside Git.
      </p>
    </Card>
    <Card heading="One window for code, notes and data" href="/features/#data">
      <p class="card-description">
        Org mode with Org-roam, a SQLite, PostgreSQL and MySQL workbench, an
        HTTP client, a container menu and spreadsheet, JSON and hex views
        replace a handful of separate tools.
      </p>
    </Card>
    <Card heading="Works where you work" href="/features/#keys">
      <p class="card-description">
        Over SSH, inside tmux and in any terminal on macOS, Windows and Linux,
        or in a native desktop window, with the whole interface in 15
        languages.
      </p>
    </Card>
    <Card heading="Safe by construction" href="/features/#trust">
      <p class="card-description">
        No <code>unsafe</code> Rust anywhere, sandboxed scripts, a database
        workbench that opens read-only, and a minimal build with no network
        or shell features at all.
      </p>
    </Card>
  </div>
</section>

{#each stories as s, i (s.n)}
  <section class={`section story${i % 2 ? ' story-flip' : ''}`} aria-labelledby={`story-${s.n}`}>
    <div class="story-text">
      <p class="story-label"><span>{s.n}</span> {s.label}{#if s.unreleased} · not released yet{/if}</p>
      <h2 id={`story-${s.n}`}>{s.title}</h2>
      <p>{s.text}</p>
      <ul>
        {#each s.points as point (point)}<li>{point}</li>{/each}
      </ul>
      <p><a href={s.href}>More about this →</a></p>
    </div>
    <figure class="demo story-demo">
      <img
        src={`/assets/demos/${s.file}.gif`}
        width="1171"
        height="784"
        loading="lazy"
        alt={s.alt}
      />
    </figure>
  </section>
{/each}
<p class="section-more"><a href="/demos/">Every demo, step by step</a></p>

<section class="section" aria-labelledby="new-heading">
  <header class="section-heading">
    <h2 id="new-heading">What’s new</h2>
  </header>
  <div class="prose centered">
    <p class="small-print">
      The current release is 3.3.0. <a href="/whats-new/">What’s new in 2.0</a>,
      or <a href="/features/#new">the complete list</a>.
    </p>
    {#if newIn33.length > 0}
      <h3 id="new-in-33-heading">New in 3.3.0</h3>
      <ul aria-labelledby="new-in-33-heading">
        {#each newIn33.slice(0, 4) as item (item.title)}
          <li><strong>{item.title}</strong> — {item.text}</li>
        {/each}
      </ul>
      <details>
        <summary>The other {newIn33.length - 4} changes in 3.3.0</summary>
        <ul>
          {#each newIn33.slice(4) as item (item.title)}
            <li><strong>{item.title}</strong> — {item.text}</li>
          {/each}
        </ul>
      </details>
      <p class="small-print">
        3.3.0 is on crates.io (<code>cargo install vix</code>); the installers and
        packages (Homebrew, npm, the installers) are still 3.1.0, the latest binary release.
        The <a href="https://github.com/vixide/vix/blob/main/CHANGELOG.md">changelog</a> lists every change.
      </p>
    {/if}
    {#if notReleased.length > 0}
      <details>
        <summary>On main, not released yet ({notReleased.length})</summary>
        <ul>
          {#each notReleased as item (item.title)}
            <li><strong>{item.title}</strong> — {item.text}</li>
          {/each}
        </ul>
        <p class="small-print">
          These are in the main branch and will ship in the next release; 3.3.0 does not have them.
        </p>
      </details>
    {/if}
  </div>
</section>

<section class="section" aria-labelledby="menus-heading">
  <header class="section-heading">
    <h2 id="menus-heading">Every menu, on video</h2>
  </header>
  <div class="demo-grid">
    {#each menuDemos as demo (demo.file)}
      <DemoFigure file={demo.file} />
    {/each}
  </div>
</section>

<section class="section" aria-labelledby="who-heading">
  <header class="section-heading">
    <h2 id="who-heading">{t('who.title')}</h2>
  </header>
  <div class="card-grid">
    {#each audiences as n (n)}
      <Card heading={t(`who.${n}.heading`)}>
        <p class="card-description">{t(`who.${n}.text`)}</p>
      </Card>
    {/each}
  </div>
</section>

<section class="section" aria-labelledby="start-heading">
  <header class="section-heading">
    <h2 id="start-heading">The keys to start with</h2>
  </header>
  <div class="prose centered">
    <table class="key-table">
      <thead>
        <tr><th scope="col">Keys</th><th scope="col">Does</th></tr>
      </thead>
      <tbody>
        <tr><td><kbd>Ctrl+P</kbd></td><td>Command palette: find files; type <code>&gt;</code> for commands, <code>@</code> for symbols, <code>:</code> for a line</td></tr>
        <tr><td><kbd>Ctrl+B</kbd></td><td>Show or hide the file explorer</td></tr>
        <tr><td><kbd>Ctrl+O</kbd> · <kbd>Ctrl+S</kbd></td><td>Open · save</td></tr>
        <tr><td><kbd>Ctrl+F</kbd> · <kbd>Ctrl+Shift+F</kbd></td><td>Find in the file · search the workspace</td></tr>
        <tr><td><kbd>Ctrl+R</kbd></td><td>Find and replace</td></tr>
        <tr><td><kbd>Ctrl+Z</kbd> · <kbd>Ctrl+Shift+Z</kbd></td><td>Undo · redo</td></tr>
        <tr><td><kbd>F1</kbd></td><td>Every shortcut in your keymap, searchable</td></tr>
        <tr><td><kbd>Ctrl+Q</kbd></td><td>Quit (Vix asks before discarding unsaved work)</td></tr>
      </tbody>
    </table>
    <p class="small-print">
      These are the default Apple keymap's bindings; on macOS <kbd>Command</kbd>
      works wherever <kbd>Control</kbd> does. See
      <a href={`${docs}getting-started/index.html`}>Getting Started</a>.
    </p>
  </div>
</section>

<section class="section" aria-labelledby="from-heading">
  <header class="section-heading">
    <h2 id="from-heading">{t('from.title')}</h2>
  </header>
  <ul class="link-grid">
    {#each comingFrom as editor (editor.slug)}
      <li><a href={`${docs}${editor.slug}/index.html`}>{t('from.link', { name: editor.name })}</a></li>
    {/each}
  </ul>
</section>

<section class="section" aria-labelledby="compare-heading">
  <header class="section-heading">
    <h2 id="compare-heading">Built in, not bolted on</h2>
  </header>
  <div class="prose centered table-scroll">
    <table class="compare-table">
      <thead>
        <tr>
          <th scope="col">Feature</th>
          {#each compareEditors as editor (editor)}<th scope="col">{editor}</th>{/each}
        </tr>
      </thead>
      <tbody>
        {#each compareRows as row (row.feature)}
          <tr>
            <th scope="row">{row.feature}</th>
            {#each row.marks as mark, i (i)}<td>{mark}</td>{/each}
          </tr>
        {/each}
      </tbody>
    </table>
    <p class="small-print">
      ✓ built in, with no plugin or extension. - not built in (a plugin or
      extension may exist). Partial: Emacs’s M-x completion is not a fuzzy
      palette, its Tree-sitter needs grammars installed, its VC commits and
      blames but stages no hunks, and its SQL mode is a console rather than a
      workbench; VS Code bundles language servers for
      only a few web languages; Helix has Git gutters, not a Git panel; Fresh has a Git log, grep and
      file finder but no staging, and its SSH workspaces are part of its
      Orchestrator. Fresh and ttt are marked from their own READMEs and
      manifests, as read on 10 November 2026. Vix’s remote editing and desktop windows
      are experimental. The
      <a href={`${docs}compare/index.html`}>full comparison</a> has
      footnotes and the places where Vix is behind.
    </p>
  </div>
</section>

<section class="section" id="install" aria-labelledby="install-heading">
  <header class="section-heading">
    <h2 id="install-heading">Install</h2>
  </header>
  <div class="prose centered">
    <p>
      Vix is one editor with eight front ends: the terminal app and seven
      native desktop windows, each on a different toolkit. Every one installs
      with <code>cargo install</code> (Rust 1.98 or newer); most also install
      with Homebrew on macOS and Linux. The desktop front ends are
      experimental. <a href="/install/">More install options</a> cover the
      installer scripts, PowerShell, npm and Linux packages.
    </p>
  </div>
  <details class="frontend-details">
    <summary>The eight front ends, and how to install each</summary>
  <div class="frontend-list">
    {#each frontends as fe (fe.name)}
      <article class="frontend" aria-labelledby={`fe-${fe.name}`}>
        <h3 id={`fe-${fe.name}`}><a href={`https://crates.io/crates/${fe.name}`}>{fe.name}</a></h3>
        <p>{fe.what} {fe.why}</p>
        {#if fe.brew}
          <CopyCommand command={`brew install --cask vixide/tap/${fe.name}`} label={`Copy the ${fe.name} Homebrew install command`} />
        {/if}
        <CopyCommand command={`cargo install --locked ${fe.name}`} label={`Copy the ${fe.name} cargo install command`} />
      </article>
    {/each}
  </div>
  </details>
</section>

<section class="section" aria-labelledby="faq-heading">
  <header class="section-heading">
    <h2 id="faq-heading">{t('faq.title')}</h2>
  </header>
  <div class="prose centered faq">
    {#each faq as n (n)}
      <details>
        <summary>{t(`faq.${n}.q`)}</summary>
        <p><Rich text={t(`faq.${n}.a`)} /></p>
      </details>
    {/each}
  </div>
</section>

<section class="section" aria-labelledby="open-heading">
  <header class="section-heading">
    <h2 id="open-heading">{t('open.title')}</h2>
  </header>
  <div class="prose centered">
    <p>
      <Rich
        text={t('open.text')}
        href="https://github.com/vixide/vix/blob/main/AI_STATEMENT.md"
      />
    </p>
    <div class="button-row">
      <a class="button button-secondary" href="https://github.com/vixide/vix">{t('open.source')}</a>
      <a class="button button-secondary" href={docs}>{t('open.docs')}</a>
      <a class="button button-secondary" href="https://github.com/vixide/vix/blob/main/CHANGELOG.md">{t('open.changelog')}</a>
    </div>
  </div>
</section>

<section class="section cta" aria-labelledby="cta-heading">
  <h2 id="cta-heading">{t('cta.title')}</h2>
  <div class="prose centered">
    <CopyCommand command="brew install vixide/tap/vix" label={t('hero.copyBrew')} />
    <p class="small-print"><Rich text={t('cta.note')} /></p>
  </div>
  <div class="button-row">
    <a class="button button-primary" href="/install/">{t('cta.all')}</a>
    <a class="button button-secondary" href="https://github.com/vixide/vix">{t('cta.star')}</a>
  </div>
</section>

<p class="small-print trademarks">
  Vim, Emacs, Spacemacs, Neovim, Helix, VS Code, Zed, Fresh, ttt, IntelliJ,
  Eclipse, Sublime Text, Claude Code and Codex are trademarks of their
  respective owners. Vix is an independent open-source project, not
  affiliated with, endorsed by or sponsored by them.
</p>
