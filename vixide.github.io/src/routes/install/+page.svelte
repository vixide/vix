<script lang="ts">
  import CopyCommand from '#lib/CopyCommand.svelte';

  const docs = 'https://vixide.github.io/vix/';
  const release = 'https://github.com/vixide/vix/releases/latest/download';
</script>

<section class="section prose centered">
  <h1>Install Vix</h1>
  <p>
    Pick whichever fits how you work — they all install the same program, and
    the command is <code>vix</code> however you install it. Only building
    from source needs a Rust toolchain.
  </p>

  <h2 id="homebrew">Homebrew (macOS, Linux)</h2>
  <CopyCommand command="brew install vixide/tap/vix" label="Copy the Homebrew install command" />

  <h2 id="script">Installer script (macOS, Linux)</h2>
  <p>Downloads the right prebuilt archive for your platform and puts <code>vix</code> on your <code>PATH</code>.</p>
  <CopyCommand
    command={`curl --proto '=https' --tlsv1.2 -LsSf ${release}/vix-tui-installer.sh | sh`}
    label="Copy the installer script command"
  />

  <h2 id="linux">Linux packages (apt, dnf, pacman)</h2>
  <p>
    On Debian 12+ and Ubuntu 22.04+, install <code>vix</code> (replacing
    <code>vix-tui</code>) and the desktop GUIs from the signed APT repository
    (Ed25519 GPG key fingerprint
    <code>82BF111F447042D14B08AF68D2724C1A0E3153FD</code>):
  </p>
  <CopyCommand
    command="sudo install -d -m 0755 /etc/apt/keyrings && curl -fsSL https://vixide.github.io/apt/vix.asc | sudo tee /etc/apt/keyrings/vix.asc >/dev/null && sudo chmod 644 /etc/apt/keyrings/vix.asc && printf 'Types: deb\nURIs: https://vixide.github.io/apt\nSuites: ./\nSigned-By: /etc/apt/keyrings/vix.asc\n' | sudo tee /etc/apt/sources.list.d/vix.sources >/dev/null && sudo apt update && sudo apt install vix"
    label="Copy the Debian and Ubuntu apt repository install command"
  />
  <p>
    See <a href={`${docs}linux-repositories/index.html`}>Linux package repositories</a>
    for key verification and removal. To install a single package file from the
    <a href="https://github.com/vixide/vix/releases/latest">latest release</a>:
  </p>
  <CopyCommand command="sudo apt install ./vix_*_amd64.deb" label="Copy the Debian and Ubuntu package file install command" />
  <CopyCommand command="sudo dnf install ./vix-*.x86_64.rpm" label="Copy the Fedora and RHEL package file install command" />
  <CopyCommand command="sudo pacman -U ./vix-*-x86_64.pkg.tar.zst" label="Copy the Arch Linux install command" />
  <p>
    They need glibc 2.35 or newer (Ubuntu 22.04+, Debian 12+, Fedora 36+,
    RHEL/Rocky 10; <code>vix</code> on x86_64 is static musl for
    <code>.rpm</code> on RHEL/Rocky 8 and 9); on older distributions, and on
    Alpine, use <code>cargo install vix</code> or the static <code>.apk</code>.
  </p>

  <h2 id="windows">Windows (PowerShell)</h2>
  <CopyCommand
    command={`powershell -ExecutionPolicy Bypass -c "irm ${release}/vix-tui-installer.ps1 | iex"`}
    label="Copy the PowerShell install command"
  />

  <h2 id="npm">npm (any platform npm supports)</h2>
  <CopyCommand command="npm install -g @vixide/vix" label="Copy the npm install command" />

  <h2 id="cargo">Cargo (any platform with Rust 1.98 or newer)</h2>
  <CopyCommand command="cargo install vix-tui" label="Copy the cargo install command" />

  <h2 id="download">Direct download</h2>
  <p>
    Prebuilt archives — <code>.tar.xz</code> for macOS and Linux,
    <code>.msi</code> and <code>.zip</code> for Windows — are attached to every
    <a href="https://github.com/vixide/vix/releases">GitHub Release</a>.
    From 2.0, Windows on ARM gets its own <code>.zip</code> and
    <code>.msi</code> as well; the desktop GUIs stay x86_64-only on Windows.
  </p>

  <h2 id="verify">Check a download</h2>
  <p>
    Each release file has a checksum, and releases after 3.3.0 also carry a
    GitHub build attestation, which proves the file was built by this
    repository's release workflow. With the GitHub CLI signed in:
  </p>
  <CopyCommand command="gh attestation verify vix-tui-x86_64-unknown-linux-gnu.tar.xz --repo vixide/vix" label="Copy the attestation check command" />
  <p>
    <a href={`${docs}verify-release/index.html`}>Verifying a download</a> covers
    every route, the checksums and the signed manifest.
  </p>

  <h2 id="not-yet">Not yet published</h2>
  <p>
    These channels have manifests, a flake or metadata in the repository, but
    nobody has installed Vix with them on a real machine yet or published
    them, so <strong>none of them works today</strong>. Use one of the
    channels above. They are listed here so you can see what is coming:
  </p>
  <ul>
    <li>winget (Windows): <code>winget install vixide.vix-tui</code></li>
    <li>Scoop (Windows): <code>scoop install vix-tui</code>, from a Vix bucket</li>
    <li>AUR (Arch): <code>yay -S vix-tui-bin</code></li>
    <li>Nix: <code>nix run github:vixide/vix</code> to try it without installing</li>
    <li><code>cargo binstall vix-tui</code>: the prebuilt archive instead of compiling (the published crate carries the metadata, but nobody has tried it yet)</li>
    <li>mise: <code>mise use -g cargo:vix-tui</code></li>
    <li>A container image: <code>docker run --rm -it ghcr.io/vixide/vix</code> (built and pushed on every version tag, but the ghcr.io package is not public yet, so <code>docker pull</code> fails)</li>
  </ul>
  <p>
    See <a href={`${docs}getting-started/index.html`}>Getting Started</a> for
    the status of each.
  </p>

  <h2 id="minimal">Minimal build</h2>
  <p>
    Every release also carries <code>vix-minimal-&lt;target&gt;</code>, a small,
    locked-down build. It leaves out the database workbench, image preview,
    scripting, the integrated terminal, the HTTP client, the AI assistant,
    Git and Jujutsu, language servers, debug adapters, the task runner and
    syntax highlighting. It links no TLS stack, makes no network connections,
    and Vix starts no other program itself. Unpack it and put <code>vix</code>
    on your <code>PATH</code>, or build it yourself:
  </p>
  <CopyCommand command="cargo build --profile minimal --no-default-features" label="Copy the minimal build command" />

  <h2 id="desktop">Desktop GUIs</h2>
  <p>
    <code>vix-gpui</code>, <code>vix-egui</code>, <code>vix-iced</code> and
    <code>vix-slint</code> ship from the same release and install the same
    way under their own names. They are experimental; <code>vix-slint</code>
    is GPL-3.0-only, and <code>vix-gtk4</code>, <code>vix-bui</code> (GPL-3.0-only,
    needs CMake) are source-only for now, and <code>vix-zgui</code> compiles from
    source with <code>cargo install --locked vix-zgui</code> or
    <code>brew install --cask vixide/tap/vix-zgui</code>. See the
    <a href="https://github.com/vixide/vix/blob/main/gui/spec/index.md">GUI spec</a>
    for platforms and run-time libraries.
  </p>
  <CopyCommand command="brew install --cask vixide/tap/vix-gpui" label="Copy the vix-gpui Homebrew install command" />

  <h2 id="source">Build from source</h2>
  <pre><code
    >{`git clone https://github.com/vixide/vix.git
cd vix
cargo run                                    # open the editor here
cargo build --release                        # binary at target/release/vix
cargo build --release --features syntax-all  # with every Tree-sitter grammar`}</code
  ></pre>
  <p>
    The default build compiles a lean set of Tree-sitter grammars (Rust,
    Markdown, JSON, TOML), since each is a sizeable compiled C parser.
  </p>
  <p>
    Cowork, real-time co-editing new in 2.0, is not in the default build
    or the prebuilt releases, and everyone in a session needs a build with
    it. Install it from crates.io with the <code>cowork</code> feature, or
    build it from a checkout with
    <code>cargo build --release --features cowork</code>:
  </p>
  <CopyCommand command="cargo install vix-tui --features cowork" label="Copy the install-with-Cowork command" />

  <h2 id="first-run">First run</h2>
  <pre><code
    >{`vix                     # open the current directory
vix src/main.rs:42:7    # open a file at line 42, column 7
vix --locale fr         # start in French
vix --help              # every command-line option`}</code
  ></pre>
  <p>
    Press <kbd>Esc</kbd> to close the welcome screen, then <kbd>Ctrl+P</kbd>
    for the command palette and <kbd>F1</kbd> for every shortcut. Use a
    <a href="https://www.nerdfonts.com/">Nerd Font</a> in your terminal for the
    file and folder icons; Vix falls back to plain characters without one.
  </p>
  <p>
    Settings are TOML in your platform's configuration directory (for example
    <code>~/.config/vix/config.toml</code> on Linux), and custom themes go in
    <code>~/.config/vix/themes/*.json</code>. See
    <a href={`${docs}getting-started/index.html`}>Getting Started</a> and
    <a href={`${docs}configuration/index.html`}>Configuration</a>.
  </p>

  <div class="button-row">
    <a class="button button-primary" href={`${docs}getting-started/index.html`}>Read Getting Started</a>
    <a class="button button-secondary" href="/features/">See all features</a>
  </div>
</section>
