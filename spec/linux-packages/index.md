# Linux packages

Every release carries native Linux packages beside dist's archives and
installers (T668), so Linux users can install with their own package manager:

| Distribution | Format | Install |
|---|---|---|
| Debian, Ubuntu and derivatives | `.deb` | `sudo apt install ./vix_<version>-1_amd64.deb` |
| Fedora, RHEL, Rocky, Alma, openSUSE | `.rpm` | `sudo dnf install ./vix-<version>-1.x86_64.rpm` |
| Alpine | `.apk` (`vix`, x86_64) | `sudo apk add --allow-untrusted ./vix_<version>-r1_x86_64.apk` |
| Arch Linux | `.pkg.tar.zst` | `sudo pacman -U ./vix-<version>-1-x86_64.pkg.tar.zst` |

`apt`, `dnf` and `pacman` also accept the release URL directly for `.rpm`
(`dnf install https://…`); for `.deb` download the file first.

## What is packaged

- **Packages:** `vix` (the terminal editor, repackaged from dist's
  `vix-tui-<target>.tar.xz` and `vix-tui-x86_64-unknown-linux-musl.tar.xz`
  archives; matches Homebrew's `vix` formula and crates.io's `vix` crate) and
  six desktop GUIs: `vix-gpui`, `vix-egui`, `vix-iced` and `vix-slint`, which
  dist releases, and `vix-bui` and `vix-zgui` (T882), which it does not
  (`dist = false`). `vix-gtk4` has no package: it links the system GTK 4,
  which differs too much between distributions to build once for all of them
  (`cargo install --locked vix-gtk4`).
- **Rename from `vix-tui` (T669).** Up to 3.5.1's initial build, the terminal
  editor package was named `vix-tui`. The `vix` package declares per-format
  transition metadata so `apt install vix-tui` / `dnf install vix-tui` still
  resolve to `vix` and upgrading replaces any existing `vix-tui` install:
  - `.deb`: `Provides: vix-tui`, `Conflicts: vix-tui`, `Replaces: vix-tui`
    (Debian Policy §7.6.2).
  - `.rpm`: `Provides: vix-tui = <version>-1`, `Obsoletes: vix-tui < <version>-1`
    (Fedora Packaging Guidelines; no `Conflicts`, avoiding an RPM
    self-conflict with `Provides`).
  - Arch `.pkg.tar.zst`: `provides = vix-tui`, `conflicts = vix-tui`,
    `replaces = vix-tui`.
  - Alpine `.apk`: `provides = vix-tui`, `replaces = vix-tui` (no `conflicts`,
    avoiding an APK self-conflict).
- **Architectures:** x86_64 (`amd64`) and aarch64 (`arm64`).
- **No rebuild.** `scripts/build-linux-packages` repackages the binaries in
  the release's own `<package>-<target>.tar.xz` archives with
  [nfpm](https://nfpm.goreleaser.com/), so a package's binary is
  byte-for-byte the one in the archive.
- **vix-bui and vix-zgui (T882).** They have no release archives, so the
  workflow builds them itself, before packaging (see "Pipeline"):
  `scripts/desktop-apps archives <version> --arch <arch> --out <dir>` builds
  every app whose `packaging/apps.json` entry says `"linux": "build"` with
  the same `cargo build --release --locked` the AppImage job uses
  ([`spec/brew/casks.md`](../brew/casks.md#linux)), and packs each as dist
  would: `<package>-<arch>-unknown-linux-gnu.tar.xz` holding
  `<package>-<arch>-unknown-linux-gnu/` with the binary, the app's own
  `LICENSE`, `README.md` and `CHANGELOG.md` (owners and times fixed, so
  the archive depends only on its files). `scripts/build-linux-packages`
  then treats them as release archives, so these packages too carry
  byte-for-byte the binary that was built. The archives are workflow
  artifacts, not release assets: a release still has no `vix-bui` or
  `vix-zgui` archive or installer. The build-time libraries come from
  `scripts/gui-build-deps`, the one list `gui.yml` and the AppImage job
  use too.
- **Files:**
  - the binary in `/usr/bin`
  - the license in `/usr/share/licenses/<package>/` (and, for `.deb`,
    `/usr/share/doc/<package>/copyright`)
  - README and CHANGELOG in `/usr/share/doc/<package>/`
  - `vix(1)` in `/usr/share/man/man1/` (`vix`)
  - a `.desktop` launcher in `/usr/share/applications/` (each GUI), named
    by the package (`Name=vix-egui`, as the Homebrew casks name the app; see
    [`spec/brew/casks.md`](../brew/casks.md)), with `GenericName=Text Editor`
    and the toolkit in `Comment`
- **License field:** each package declares its binary's own license, read
  from its `Cargo.toml` (see [`spec/license/index.md`](../license/index.md),
  "Binary licenses"), so `vix-slint` and `vix-bui` are GPL-3.0-only and
  `vix-zgui` has the `gui/` workspace's license (`license.workspace =
  true`).

## Which build, and what it needs

- **Most packages are glibc builds**, needing glibc 2.35 or newer: every
  `.deb`, every Arch package, every GUI package, and the aarch64 packages
  (Ubuntu 22.04+, Debian 12+, Fedora 36+, RHEL/Rocky 10).
- **Static musl `vix` (T670).** The release's
  `x86_64-unknown-linux-musl` build (`vix-tui-x86_64-unknown-linux-musl.tar.xz`)
  is fully static (no libc dependency; verified on real Alpine).
  `scripts/build-linux-packages` packages it as the Alpine `.apk` and as the
  x86_64 `vix` `.rpm`, so that `.rpm` also installs on RHEL/Rocky 8 and 9
  (older glibc). RHEL/Rocky 9+ verifies the Ed25519-signed `.rpm` via `dnf`,
  while RHEL/Rocky 8 (RPM 4.14, which predates Ed25519 OpenPGP support)
  installs it with `rpm -Uvh --nosignature` after checking
  `linux-packages.sha256` or GitHub build attestations. It declares no
  dependencies. Only `vix` has a musl build; if
  a release lacks the archive, the x86_64 `.rpm` falls back to the glibc build
  and no `.apk` is made. The `.apk` is unsigned (install with
  `--allow-untrusted`). `scripts/test-build-linux-packages` tests this
  selection with a stub nfpm.
- **Dependencies.** The packages declare glibc, plus each binary's directly
  linked libraries:
  - `vix-gpui`: xkbcommon, xkbcommon-x11, xcb
  - `vix-slint`: fontconfig
  - `vix-bui`: the C++ runtime (`libstdc++6`, `libstdc++`; Arch's
    `gcc-libs`, already there for glibc), since BUI's C kit carries Blender
    C++ sources. Its FreeType is vendored and linked in.
  - `vix-zgui`: fontconfig (zgui's text stack uses fontique without its
    `fontconfig-dlopen` feature, so it links `libfontconfig.so.1`)
- **Run-time libraries.** The GUIs load the windowing and GPU libraries with
  `dlopen`, so these never appear as linked libraries: xkbcommon, Wayland or
  X11 with Xcursor/Xrandr/Xi, and Vulkan (`vix-gpui`, `vix-iced`,
  `vix-zgui`) or EGL/GL (`vix-egui`, `vix-slint`).
  - `vix-bui` loads only libX11 (BUI's X11 window host) and fontconfig
    (fontique's `fontconfig-dlopen`). BUI has no Wayland host, so on a
    Wayland session it runs through XWayland, and it draws in software:
    `vix-bui` builds BUI without its OpenGL renderer (no `gpu` feature).
  - A dependency is listed once: a run-time library that is also linked
    is a dependency, not also a recommendation.
  - `.deb` and `.rpm` list them as *recommends*.
  - Arch lists them as dependencies, because pacman has no recommends.

## Pipeline

- **Release.** `.github/workflows/linux-packages.yml` is a dist custom
  publish job (`publish-jobs = ["./publish-homebrew", "./publish-npm", "./linux-packages"]` in
  `dist-workspace.toml`), so it runs after the GitHub Release is created. It:
  1. builds `vix-bui` and `vix-zgui` in the `gui-archives` job, a matrix
     over x86_64 on `ubuntu-22.04` and aarch64 on `ubuntu-22.04-arm` (the
     runners dist builds the other GUIs on, so the same glibc 2.35), from
     the tagged sources, and hands the archives to the next job as workflow
     artifacts. It needs the release gate on a manual run, as the packaging
     job does, and sees no secrets (`contents: read`);
  2. downloads the release's Linux archives and adds those two;
  3. builds the packages;
  4. install-tests them on Debian 12, Ubuntu 22.04, Fedora 41 and Arch. Each test checks that the package manager resolves the
     dependencies, `vix --version` runs, `dpkg -s vix` includes
     `Provides: vix-tui`, and every GUI package built is installed and its
     `ldd` has no "not found". Fedora 41 and Rocky 9 import
     `packaging/gpg/vix-archive-keyring.asc` before `dnf install` so signed
     `.rpm` packages verify. The static `.apk` (`vix_[0-9]*.apk`) is tested
     on `alpine:3` and the static `vix` `.rpm` (`vix-[0-9]*.x86_64.rpm`,
     matching neither `vix-egui-*` nor other GUIs) also on Rocky 9 and on
     Rocky 8 (RPM 4.14, before Ed25519 OpenPGP support, tested with
     `rpm -Uvh --nosignature`);
  5. attests the packages and `linux-packages.sha256` as built by this
     workflow (T1092) and uploads them to the release, then deletes any
     superseded `vix-tui_<version>-*.{deb,apk}` or
     `vix-tui-<version>-*.{rpm,pkg.tar.zst}` assets on that release so
     `linux-packages.sha256` and repository downloads stay clean. The job holds
     an identity token for attesting, and compiles nothing;
  6. fails the run if any of the seven packages (`vix` and the six GUIs) has
     no `.deb` for either architecture, or `gui-archives` failed. This comes
     after the upload, so a failed `vix-bui` or `vix-zgui` build leaves only
     that package out of the release (the same choice as the AppImage job);
  7. leaves APT publishing to the local `scripts/cargo-dist-apt` workflow
     (`vixide/apt`, `https://vixide.github.io/apt`, see "Package
     repositories"). The optional `package-repos` job prints a notice and
     exits 0 unless `VIX_PACKAGES_GPG_KEY` is configured in GitHub Secrets.
- **Manual run.** The same workflow can be run by hand (`workflow_dispatch`
  with a tag) to add packages to an existing release. `gui-archives`
  builds the tag's own sources, so for a tag older than T882 (without
  `scripts/desktop-apps archives`) that job fails and only the other five
  packages are uploaded.
- **Locally.** `python3 scripts/build-linux-packages --version <v>
  --archives <dir> --out <dir>` uses nfpm from `PATH`, or otherwise the
  pinned `goreleaser/nfpm` image through docker or podman.

## Package repositories

### Signed Debian/Ubuntu APT repository (`vixide/apt`, T669a)

A signed, multi-version Debian/Ubuntu APT repository is **published** at
`https://vixide.github.io/apt` (served by GitHub Pages from `vixide/apt`)
using the `cargo-dist-apt` flat DEB822 layout (`Suites: ./`), so
`apt install vix` and `apt upgrade` work without storing any private GPG key
in GitHub Actions secrets. It is signed with Ed25519 GPG key
`82BF111F447042D14B08AF68D2724C1A0E3153FD` (public key committed at
[`packaging/gpg/vix-archive-keyring.asc`](../../packaging/gpg/vix-archive-keyring.asc)).

- **Package metadata.** All seven Linux-packaged manifests (`tui/Cargo.toml`
  with `name = "vix"`, `provides = "vix-tui"`, `conflicts = "vix-tui"`,
  `replaces = "vix-tui"`, plus `gui/vix-{gpui,egui,iced,slint,bui,zgui}/Cargo.toml`)
  carry `[package.metadata.deb]` with explicit `depends` and `recommends`
  matching `scripts/build-linux-packages`, so `cargo deb` and `cargo dist-apt`
  produce accurate dependencies even when cross-compiling.
- **Publisher.** `scripts/cargo-dist-apt` (or `make publish-apt`) accepts
  `cargo-dist-apt`'s CLI flags and env vars (`--gpg-key-id`, `--git-org`,
  `--pkg-name`, `--tag`, `APT_DIR`, `REPO_URL`, `PAGES_URL`) plus
  `--from-release [TAG]`, `--from-dir DIR`, `--no-push`, and
  `--no-verify-apt`:
  - Default mode runs `cargo dist build` and `cargo deb --no-build --no-strip`.
  - `--from-release [TAG]` downloads `*.deb` from the GitHub Release (and
    repackages `vix` from `vix-tui-*-unknown-linux-gnu.tar.xz` via
    `scripts/build-linux-packages` if the release predates the rename).
  - Restores previous `*.deb` files from `origin/main` (omitting legacy
    `vix-tui_*.deb` once `vix_*.deb` is present), exports `vix.asc` and
    verifies its primary fingerprint against `VIX_APT_EXPECTED_FINGERPRINT`
    (default `82BF111F447042D14B08AF68D2724C1A0E3153FD`), and writes
    `.nojekyll`, `README.md`, and `index.html`.
  - Runs `dpkg-scanpackages --multiversion`, `gzip -9cn`, and
    `apt-ftparchive release` natively on Linux or inside a disposable
    `debian:12` container (`podman`/`docker`) on macOS, while keeping GPG
    signing (`Release.gpg`, `InRelease`) and `git commit -S` strictly on the
    host.
  - Verifies the built repository inside `debian:12` (`apt-get update` +
    `apt-get install vix` + `vix-tui` alias) before pushing to `vixide/apt`.
- **Key rotation (before `2028-12-26`).** Extend the key's expiry or generate
  a new Ed25519 key, update `packaging/gpg/vix-archive-keyring.asc`,
  `scripts/packaging`, `scripts/cargo-dist-apt`, `scripts/build-package-repos`,
  `Makefile`, `.github/workflows/linux-packages.yml`, and the docs, then
  re-run `make publish-apt APT_ARGS="--from-release <version>"`.

### Optional CI pooled APT/DNF tree (`scripts/build-package-repos`, T669)

`scripts/build-package-repos` remains in-tree as an optional CI builder for a
pooled APT + `createrepo_c` RPM tree (`dists/stable`, `pool/main/`, `rpm/`,
`vix-archive-keyring.gpg`, `vix.asc`, `vix.sources`, `vix.repo`, `README.md`,
`.nojekyll`). In `linux-packages.yml`, the `package-repos` job intentionally
prints a notice and exits 0 when `VIX_PACKAGES_GPG_KEY` is unset (the default,
since APT publishing is done locally with `scripts/cargo-dist-apt`). If
`VIX_PACKAGES_GPG_KEY`, `VIX_PACKAGES_REPO`, and `VIX_PACKAGES_TOKEN` are set,
it builds with `--fingerprint "$FINGERPRINT"` (verifying against
`VIX_PACKAGES_GPG_FINGERPRINT`) and force-pushes the newest
`VIX_PACKAGES_KEEP` (default 5) versions.

- **Tests.** `scripts/test-build-package-repos` (its own `scripts/check`
  step, id `test-build-package-repos`, and a release check) tests
  `scripts/build-package-repos` and runs `scripts/test-cargo-dist-apt`, which
  tests `scripts/cargo-dist-apt` end-to-end offline using stub
  `dpkg-scanpackages`/`apt-ftparchive`, a bare git remote, a throwaway SSH
  commit-signing key, and a throwaway Ed25519 GPG key (verifying `InRelease`,
  `Release.gpg`, fingerprint mismatch rejection, `vix-tui` omission, and
  multi-version history restoration). `scripts/packaging check` verifies
  `packaging/gpg/vix-archive-keyring.asc` matches
  `82BF111F447042D14B08AF68D2724C1A0E3153FD` and that all seven packaged
  manifests declare `[package.metadata.deb]`.
- **Users.** [`docs/linux-repositories/index.md`](../../docs/linux-repositories/index.md)
  shows the apt setup and direct `.rpm` install.

## Not yet

- **Hosted DNF/YUM repository (T669).** The Debian/Ubuntu APT repository is
  published (`vixide/apt`), while a hosted DNF/YUM repository is not yet
  published; RPM users install `.rpm` files from GitHub Releases directly.
- **Distribution archives.** Getting Vix into Debian, Fedora, Alpine or the
  AUR proper is a packaging and maintenance commitment per distribution, not
  a build step.
- **Alpine and Arch package signatures.** `.apk` and Arch `.pkg.tar.zst`
  packages carry no package-level GPG signature (`.apk` installs with
  `--allow-untrusted`). Use the release's `linux-packages.sha256` and GitHub
  build attestations to verify downloads.
