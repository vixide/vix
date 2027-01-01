# Linux package repositories

> **The APT repository holds no packages yet** (checked 31 December 2026): its
> address serves only the signing key, so `apt update` fails with the setup
> below. Until it is filled, install the `.deb` file from the
> [latest release](https://github.com/vixide/vix/releases/latest) with
> `sudo apt install ./vix*_amd64.deb`.

Once it is filled and configured, your package manager installs Vix by name
and `apt upgrade` brings each new release. It carries `vix` (the terminal
editor, replacing `vix-tui`) and the desktop apps `vix-egui`, `vix-gpui`,
`vix-iced`, `vix-slint`, `vix-bui` and `vix-zgui`, for x86_64 and aarch64,
keeping previous release versions installable.

The APT repository's address is `https://vixide.github.io/apt` (served by
GitHub Pages from `vixide/apt`), and it is signed with Ed25519 GPG key
`82BF111F447042D14B08AF68D2724C1A0E3153FD` (public key committed at
[`packaging/gpg/vix-archive-keyring.asc`](../../packaging/gpg/vix-archive-keyring.asc)).

## Debian and Ubuntu (apt)

Debian 12+ and Ubuntu 22.04+. The repository is signed; apt trusts its key
only for this source (`Signed-By`), not for every source on the system.

```sh
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://vixide.github.io/apt/vix.asc | sudo tee /etc/apt/keyrings/vix.asc >/dev/null
sudo chmod 644 /etc/apt/keyrings/vix.asc

cat <<'SOURCES' | sudo tee /etc/apt/sources.list.d/vix.sources >/dev/null
Types: deb
URIs: https://vixide.github.io/apt
Suites: ./
Signed-By: /etc/apt/keyrings/vix.asc
SOURCES

sudo apt update
sudo apt install vix            # or vix-egui, vix-gpui, vix-iced, vix-slint, vix-bui, vix-zgui
```

`vix` replaces `vix-tui` (the package name up to and including 3.5.1):
`sudo apt install vix-tui` resolves to `vix`, and upgrading replaces an
existing `vix-tui` installation automatically.

## Checking the key

Before trusting the key, confirm that its fingerprint matches:

```text
82BF 111F 4470 42D1 4B08  AF68 D272 4C1A 0E31 53FD
```

(compact form: `82BF111F447042D14B08AF68D2724C1A0E3153FD`, committed in
[`packaging/gpg/vix-archive-keyring.asc`](../../packaging/gpg/vix-archive-keyring.asc)
and listed in the [Vix README](https://github.com/vixide/vix#readme)):

```sh
curl -fsSL https://vixide.github.io/apt/vix.asc | gpg --show-keys --with-fingerprint
```

## Fedora, RHEL, Rocky and Alma (rpm)

A hosted DNF/YUM repository is **not published yet** (T669). Download the
`.rpm` file from the
[latest GitHub Release](https://github.com/vixide/vix/releases/latest) and
install it directly (3.5.1's file is named `vix-tui-3.5.1-1.x86_64.rpm`; the
files after it start with `vix-<version>`):

```sh
sudo dnf install ./vix-<version>-1.x86_64.rpm
```

Fedora 36+ and RHEL/Rocky/Alma 9+ support the static x86_64 `vix` `.rpm` (the
GUI packages need glibc 2.35 or newer, such as Fedora 36+ or
RHEL/Rocky/Alma 10+). (RHEL/Rocky/Alma 8 ships RPM 4.14, which predates
Ed25519 OpenPGP signatures: verify `linux-packages.sha256` and install with
`sudo rpm -Uvh --nosignature ./vix-<version>-1.x86_64.rpm`.)

## Publishing the APT repository (maintainers)

`scripts/cargo-dist-apt` (or `make publish-apt`) builds or stages `.deb`
packages, restores older `.deb` files from `vixide/apt`, generates
`README.md`, `index.html`, `Packages`, `Packages.gz`, and `Release`, signs
with your local GPG key, and pushes a signed Git commit to `vixide/apt`:

```sh
make publish-apt APT_ARGS="--from-release 3.5.1"
```

On Linux it runs `dpkg-scanpackages` and `apt-ftparchive` natively; on macOS
it runs them inside a disposable `debian:12` container (`podman` or `docker`)
while keeping GPG signing and `git commit -S` strictly on the host. Every
packaged crate also carries `[package.metadata.deb]` for direct `cargo deb`
and `cargo dist-apt` compatibility.

## Removing the APT repository

```sh
sudo rm /etc/apt/sources.list.d/vix.sources /etc/apt/keyrings/vix.asc
```

How the packages and repositories are built and signed:
[`spec/linux-packages/index.md`](../../spec/linux-packages/index.md), "Package
repositories".
