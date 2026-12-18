# Rust `.cargo/config.toml` MUSL

Cross-compiling to the Linux MUSL static target (`x86_64-unknown-linux-musl`)
from macOS needs a real cross-toolchain, not the host's own `musl-gcc`
wrapper (which targets the host and can't produce Linux objects — vendored C
dependencies like `tikv-jemalloc-sys` (jemalloc, the MUSL global allocator,
T1056), the tree-sitter grammars, and image codecs fail to compile without
one). jemalloc is built by its own `configure` and `make`, which take the
compiler from the `CC_x86_64-unknown-linux-musl` setting below, so the build
host also needs `make`. Install it via Homebrew:

```sh
brew install FiloSottile/musl-cross/musl-cross
```

Then in `.cargo/config.toml` (repo root — this key is ignored inside
`Cargo.toml` itself, which only accepts platform-specific *dependency*
tables):

```toml
[target.x86_64-unknown-linux-musl]
linker = "x86_64-linux-musl-gcc"
```

`CC_`/`CXX_`/`AR_` overrides for vendored C code also belong in cargo's config
(under `[env]`), pointed at the matching cross compilers/archiver:

```toml
[env]
CC_x86_64-unknown-linux-musl = "x86_64-linux-musl-gcc"
CXX_x86_64-unknown-linux-musl = "x86_64-linux-musl-g++"
AR_x86_64-unknown-linux-musl = "x86_64-linux-musl-ar"
```

The same file (`.cargo/config.toml`) also configures the
`x86_64-pc-windows-gnu` cross target the same way, via `mingw-w64`
(`brew install mingw-w64`) — see the file itself for the exact entries. A
plain `cargo build --target x86_64-unknown-linux-musl` then cross-compiles
correctly; the Makefile's `build-linux`/`build-windows` targets rely on
exactly this.

## Static, non-PIE link (T670)

The musl target must produce a fully static executable. The target table
therefore also sets

```toml
rustflags = ["-C", "target-feature=+crt-static", "-C", "relocation-model=static"]
```

Without it, linking through a `musl-gcc` wrapper gave a dynamically linked
PIE with `INTERP /lib/ld-musl-x86_64.so.1`: it could not start on glibc
systems and crashed at startup on Alpine. `scripts/check-static-binary`
fails if a binary is dynamically linked or has a `PT_INTERP`; it runs after
the build in `release-minimal.yml` and over the musl release archive in
`linux-packages.yml`. (A `RUSTFLAGS` environment variable replaces this
config setting, so release jobs must not set one.) dist's build does not pick
up this setting either: 2.0.1's musl archive was a dynamic PIE. So
`.github/dist/build-setup.yml` sets the same two flags as
`CARGO_ENCODED_RUSTFLAGS`, which outranks every other source, in the musl
build job only (T771).

**Real-Alpine confirmation (T670).** `.github/workflows/musl-alpine-check.yml`
is manual-only (`workflow_dispatch`). On an x86_64 Ubuntu runner it builds
`vix-tui` for this target with the `dist` profile (no `RUSTFLAGS`), then runs
`scripts/check-alpine`: `file` and `ldd` output, `scripts/check-static-binary`,
and the binary in an `alpine:3` container with `--version` and `--doctor`
(exit 0 or 1 accepted, since Alpine has no git). It uploads nothing.
`scripts/test-check-alpine` tests the script without Docker. Passed on real
x86_64 Alpine (run 42127678554, 2026-11-06): "statically linked" and
`vix --doctor` ran. dist's own generated release job still has no such
check; `linux-packages.yml` checks the release's musl archive afterwards. It
caught 2.0.1's dynamic archive, and the next release must confirm the fix
(T670a).

**jemalloc on the shipped target (T1056).** On 2026-12-17 `vix-tui` was
built for `x86_64-unknown-linux-musl` with the `dist` profile and dist's
`CARGO_ENCODED_RUSTFLAGS`, in an amd64 `rust:1.100.0-alpine` container
under emulation (jemalloc's `configure` and `make` used Alpine's musl
`gcc`, symlinked to the `x86_64-linux-musl-*` names this file sets). In a
plain amd64 `alpine:3` container the binary ran `--version` and
`--doctor`, whose allocator row read jemalloc's statistics (`jemalloc:
1.5 MiB allocated, 5.5 MiB resident`); `file`, `readelf` (type EXEC, no
INTERP) and `scripts/check-static-binary` confirmed the static, non-PIE
link.
