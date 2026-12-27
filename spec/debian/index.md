# Debian

Vix ships `.deb` packages (`vix`, replacing `vix-tui`, and the six desktop
GUIs), plus `.rpm`, `.apk` and Arch packages, built from each release's Linux
binaries, and a signed multi-version APT repository at
`https://vixide.github.io/apt` (`sudo apt install vix`, served from
`vixide/apt`, flat DEB822 `Suites: ./`, published with
`scripts/cargo-dist-apt` / `make publish-apt`, signed with Ed25519 GPG key
`82BF111F447042D14B08AF68D2724C1A0E3153FD`, public key in
[`packaging/gpg/vix-archive-keyring.asc`](../../packaging/gpg/vix-archive-keyring.asc));
see [`spec/linux-packages/index.md`](../linux-packages/index.md) and
[`docs/linux-repositories/index.md`](../../docs/linux-repositories/index.md).
What follows describes the release pipeline before that, and is kept for its
pointer to the generic Debian packaging reference.

Before T668, Vix did not ship a `.deb` package. Releases are produced by
[`dist`](https://opensource.axo.dev/cargo-dist/) (see
[`spec/ci/index.md`](../ci/index.md)): shell/PowerShell installer scripts, an
npm package, a Homebrew formula, and a Windows MSI — no Debian packaging in
the pipeline today. [`debian-packaging.md`](debian-packaging.md) is a generic
reference on how Debian packaging works in general, kept here as a starting
point if `.deb` support is ever added; it is not a description of how Vix
itself ships.
