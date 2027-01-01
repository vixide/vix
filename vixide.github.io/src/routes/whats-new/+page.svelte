<script lang="ts">
  const docs = 'https://vixide.github.io/vix/';

  // Every 3.x item is taken from the main repo's CHANGELOG.md ([3.0.0] to
  // [3.5.1]); keep the two in agreement.
  const highlights3 = [
    {
      title: 'Your files are safer',
      tag: '3.5.1',
      text: 'Fixes for cases where Vix could overwrite a file or lose text. A typing error in config.toml no longer lets the defaults replace the file. Creating, linking to or renaming an Org note never replaces another file. Org captures go into the buffer you have open, and one that cannot be filed comes back. Update if you use Org notes or edit config.toml by hand.',
      href: 'https://github.com/vixide/vix/blob/main/CHANGELOG.md'
    },
    {
      title: 'Untrusted folders stay quiet',
      tag: '3.5',
      text: 'A repository can name programs for Git to run. In a workspace you have not trusted, Vix’s own Git runs now start none of them, so looking at a folder someone sent you cannot run its commands. Until you trust it, a file with a Git filter may be listed as modified. This is a security fix: update if you open folders from others.',
      href: `${docs}threat-model.html`
    },
    {
      title: 'Faster where it was slow',
      tag: '3.5',
      text: 'Restoring 50 files of 1 MiB takes 61 ms and 71 MiB of memory, down from 277 ms and 681 MiB. Org Column View over 5,000 headlines opens in 18 ms instead of 11.6 s, a health check over 8,000 notes takes about 50 ms instead of 17 s, and indenting thousands of lines no longer freezes the editor.',
      href: `${docs}performance/index.html`
    },
    {
      title: 'Undo a word at a time',
      tag: '3.4',
      text: 'Undo takes back a typed word, not a letter: characters typed in a row join one step until a space, a caret move, another kind of edit or a pause of a second, with several carets too, and Undo and Redo put every caret and selection back. The undo_pause_ms setting changes the pause; 0 brings back one step per character. The Vi keymap keeps its own undo units.',
      href: `${docs}undo-store/index.html`
    },
    {
      title: 'Your agent, kept in check',
      tag: '3.4',
      text: 'vix --mcp redacts credentials (cloud and Git-host tokens, private keys, password= values) from the file text it hands an agent, and logs each request without its contents. With --mcp-suggest an agent can propose an edit, which opens in the same hunk-by-hunk review as a coding agent’s writes and is dropped if the file changed meanwhile. Two commands install the server in Claude Code, and there are a Cursor plugin, a Gemini CLI extension and a Claude Desktop bundle.',
      href: `${docs}mcp-server/index.html`
    },
    {
      title: 'A terminal that knows your commands',
      tag: '3.4',
      text: 'zsh, bash and fish in Vix’s terminal mark each prompt as succeeded, failed or running, and Ctrl+Up and Ctrl+Down step between commands, without editing your startup files. vix FILE typed in that terminal opens the file in the Vix around it instead of starting a second one.',
      href: `${docs}terminal/index.html`
    },
    {
      title: 'Org as Emacs writes it',
      tag: '3.3',
      text: 'The agenda lays out a day, week or month as Emacs Org 9.8.7 does, with deadline warnings and overdue items carried to today. Files declare their own TODO keywords, repeating tasks move on when done, state changes are logged, #+STARTUP folds a file as it opens, and a file Emacs has locked is never written behind its back. Checked against more than a hundred cases recorded with Emacs itself.',
      href: `${docs}org/index.html`
    },
    {
      title: 'Tables you can point at',
      tag: '3.3',
      text: 'The Table Editor, Org Column View and the database results grid share one grid: click and drag to select, sort by several columns, resize and fit columns, and a right-click menu to copy rows as CSV, JSON or SQL. It reads only the rows on screen, so a 100,000-row CSV opens in about a tenth of a second.',
      href: `${docs}edit-table/index.html`
    },
    {
      title: 'Notes that keep their links',
      tag: '3.3',
      text: 'Markdown notes get backlinks and unlinked mentions, a health check for broken links and orphan notes, and link updates across the project when a note is renamed or moved. In a trusted workspace with markdown-oxide or Marksman installed, [[ completes wiki links and Go to Definition follows them.',
      href: `${docs}markdown-preview/index.html`
    },
    {
      title: 'Git, the IntelliJ way',
      tag: '3.2',
      text: 'Named changelists that commit, shelve and unshelve on their own; a three-pane merge editor (theirs, result, yours) for conflicts; optional Code Cleanup on commit; and a dependency view of what your workspace declares.',
      href: `${docs}git-hunks-and-conflicts/index.html`
    },
    {
      title: 'Notebooks and PDFs',
      tag: '3.2',
      text: 'An .ipynb opens as its cells with their saved outputs: edit, add, move, split and merge cells, and run them on a kernel in a build with the jupyter feature. A .pdf opens one page at a time in the terminal (with Poppler installed), with zoom, go to page and its text for search and copy.',
      href: `${docs}jupyter/index.html`
    }
  ];

  const more3 = [
    ['Scripted sessions', 'vix --script FILE plays keys, typed text, actions and waits on screen text against a headless Vix, with screenshots, a JSON dump of its state and checks of saved bytes, and fails with the line that went wrong: smoke tests and demos without a terminal.'],
    ['Programs that misbehave', 'A missing program is named with where to get it, instead of “No such file or directory”; helpers that hang are stopped, and output too large to be real is refused instead of filling memory.'],
    ['Steady on long sessions', 'A frame no longer slows down as messages or undo history pile up, a Markdown file that is one long paragraph redraws only around the screen, and the grids read only the rows they show.'],
    ['Stricter numbers (3.0)', '3.0 is a major version because out-of-range values became errors instead of quietly turning into a nearby value, across the vix-* crates and the script API. The changelog’s Breaking items list each one.']
  ];

  // Every 2.0 item is taken from the main repo's CHANGELOG.md ([2.0.0]) and
  // docs/whats-new-2-0/index.md; keep the three in agreement.
  const highlights = [
    {
      title: 'Remote editing over SSH',
      tag: 'experimental',
      text: 'vix ssh://user@host/path, or File → Open Remote…, opens a folder on another machine with nothing installed there. Search, Git and the terminal run on the remote machine; once you trust the workspace, so do language servers, the debugger and tasks. Docker and Podman containers and dev containers work the same way. Kubernetes and WSL are built but so far tested only against a stand-in.',
      href: `${docs}remote-editing/index.html`
    },
    {
      title: 'Cowork',
      tag: 'opt-in build',
      text: 'Edit the same files together in real time: single-use invites, the host approves each guest, everyone’s cursors in their own color, conflict-free merging, a session chat and a terminal shared read-only by default. Encrypted, with no server in between. Not in the default build or the prebuilt releases: everyone in a session needs a build made with the cowork feature.',
      href: `${docs}cowork/index.html`
    },
    {
      title: 'IM menu',
      tag: 'Matrix not built',
      text: 'Code-aware chat: a local Notes conversation, IRC (IRCv3 over TLS), path:line references that open on Enter, and threads anchored to lines of your files, stored in .vix/im/threads/ so Git can share them.',
      href: `${docs}im/index.html`
    },
    {
      title: 'IDE features',
      tag: '',
      text: 'Local History (a snapshot on every save, with diff and restore), Search Everywhere, a Refactor menu, Organize Imports and Code Cleanup, named run configurations, Peek Definition, CodeLens and postfix completion.',
      href: `${docs}ide-parity/index.html`
    },
    {
      title: 'Large File Viewer',
      tag: '',
      text: 'File → Open in Large File Viewer… reads a multi-gigabyte file read-only without loading it. On an Apple M4 Max with a warm cache, a 4 GiB log shows its first screen in under a millisecond and is fully indexed in about half a second; the viewer alone uses under 5 MiB of memory (measured with a 2.0.0 pre-release).',
      href: `${docs}large-file-viewer/index.html`
    },
    {
      title: 'Lighter everyday editing',
      tag: '',
      text: 'A 100 MB log opened as a buffer now takes 126 MiB instead of 1.1 GiB, and an idle Vix uses no CPU instead of about 7.5% of a core. The image-support probe no longer delays the first screen.',
      href: `${docs}performance/index.html`
    }
  ];

  const more = [
    ['Containers', 'An OC menu for Docker, Podman and nerdctl: containers, images, volumes, networks, pods, Compose and builds. Every removing or running command shows its exact command first.'],
    ['AI when you want it', 'ai = "off" hides the AI menu and refuses every AI request. vix --mcp gives an agent a read-only view of a workspace. Inline ghost-text completion is off by default. A first slice of an Agent Client Protocol client works in trusted workspaces only.'],
    ['Editing', 'Multiple-caret depth, an Undo Tree, hot exit, safe saving that keeps hard links and owners, legacy encodings, and Compare Files side by side (vix --diff OLD NEW).'],
    ['Code intelligence and debugging', 'LSP status and progress, snippet completions, on-type formatting, call and type hierarchies, and a debugger with conditions, logpoints, exception filters, attach and threads.'],
    ['Git', 'An interactive commit graph, interactive rebase and cherry-pick, stash list and worktrees, a choosable change-gutter base and a read-only branch review.'],
    ['Terminal and tools', 'Several terminals with scrollback, Ctrl+click on path:line:col to open it, a REST client, a FHIR client, HL7 v2 view and MLLP send, a Todo Tree, your project’s own Prettier, and an opt-in Jupyter kernel.'],
    ['Project environments', 'A .venv, direnv or mise environment is applied to language servers, tasks and the terminal; direnv and mise run only in a workspace you have trusted.'],
    ['Windows on ARM', 'A native aarch64 .zip and .msi, alongside the Linux .deb, .rpm and Arch packages every release has carried since 1.8.0.']
  ];
</script>

<section class="section prose centered">
  <h1>What’s new in Vix</h1>
  <p>
    Vix is at 3.5. Below are the highlights of the 3.x releases, newest
    first, then what 2.0 brought. Everything listed is built and tested;
    where something needs a custom build or is partial, it says so. The full
    record is the
    <a href="https://github.com/vixide/vix/blob/main/CHANGELOG.md">changelog</a>.
  </p>
</section>

<section class="section" aria-labelledby="highlights3-heading">
  <header class="section-heading">
    <h2 id="highlights3-heading">New in 3.x</h2>
  </header>
  <div class="prose centered">
    <ul>
      {#each highlights3 as item (item.title)}
        <li>
          <strong><a href={item.href}>{item.title}</a></strong>{item.tag ? ` (${item.tag})` : ''} — {item.text}
        </li>
      {/each}
    </ul>
    <ul>
      {#each more3 as [title, text] (title)}
        <li><strong>{title}</strong> — {text}</li>
      {/each}
    </ul>
  </div>
</section>

<section class="section prose centered">
  <h2>What’s new in Vix 2.0</h2>
  <p>
    2.0 takes Vix off your own machine and out of your own chair: edit a
    folder on another machine, edit the same file with other people, chat
    about code without leaving the editor, and open files too big for any
    editor to load. Everything below is built and tested; where something is
    experimental, opt-in or partial, it says so.
  </p>
  <p>
    The full record is the
    <a href="https://github.com/vixide/vix/blob/main/CHANGELOG.md">changelog</a>;
    the same notes are in the documentation as
    <a href={`${docs}whats-new-2-0/index.html`}>What’s new in 2.0</a>.
  </p>
</section>

<section class="section" aria-labelledby="highlights-heading">
  <header class="section-heading">
    <h2 id="highlights-heading">The big six</h2>
  </header>
  <div class="prose centered">
    <ul>
      {#each highlights as item (item.title)}
        <li>
          <strong><a href={item.href}>{item.title}</a></strong>{item.tag ? ` (${item.tag})` : ''} — {item.text}
        </li>
      {/each}
    </ul>
  </div>
</section>

<section class="section" aria-labelledby="more-heading">
  <header class="section-heading">
    <h2 id="more-heading">Also new</h2>
  </header>
  <div class="prose centered">
    <ul>
      {#each more as [title, text] (title)}
        <li><strong>{title}</strong> — {text}</li>
      {/each}
    </ul>
    <p>
      <a href="/features/#new">The complete list is on the Features page.</a>
    </p>
  </div>
</section>

<section class="section" aria-labelledby="upgrading-heading">
  <header class="section-heading">
    <h2 id="upgrading-heading">Upgrading</h2>
  </header>
  <div class="prose centered">
    <ul>
      <li>
        <strong>The <code>vix</code> command and your settings files keep
        working.</strong> For example <code>auto_save = true</code> and
        <code>false</code> still load.
      </li>
      <li>
        <strong>Terminal:</strong> Tools → Terminal and <kbd>Ctrl+]</kbd> now
        hide the terminal, which keeps running; Tools → Terminal → Close
        Terminal stops it.
      </li>
      <li>
        <strong>Using the crates as a library:</strong> 2.0 is a major version
        because the <code>vix-*</code> crates made breaking API changes
        (typed errors, <code>#[non_exhaustive]</code> on types that keep
        growing, a smaller public surface on <code>App</code>) so later
        additions can be non-breaking. The changelog’s Breaking section lists
        each one.
      </li>
      <li><strong>Building from source</strong> needs Rust 1.97 or newer.</li>
    </ul>
  </div>
</section>

<section class="section" aria-labelledby="not-yet-heading">
  <header class="section-heading">
    <h2 id="not-yet-heading">Not in 2.0 yet</h2>
  </header>
  <div class="prose centered">
    <ul>
      <li>
        The winget, Scoop, AUR, Nix and mise channels are not published,
        <code>cargo binstall</code> is untested, and the container image is
        built but not public yet. Use one of the
        <a href="/install/">install routes that work today</a>.
      </li>
      <li>There is no apt or dnf repository; update by installing the next package.</li>
      <li>
        Matrix chat is planned, not built. Kubernetes and WSL workspaces are
        not yet tested against real systems.
      </li>
      <li>Cowork and Jupyter need a custom build.</li>
    </ul>
    <div class="button-row">
      <a class="button button-primary" href="/install/">Install Vix</a>
      <a class="button button-secondary" href="/features/#new">All new features</a>
    </div>
  </div>
</section>
