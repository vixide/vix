# main.rs and lib.rs boilerplate

Every compilation root of the `vix` package — `tui/src/main.rs`, `tui/src/lib.rs`, each
file under `tests/` and `tui/examples/` (and `tui/benches/`, if any) — must begin with
comprehensive rustdoc comments. The lint policy (`unsafe_code`, `missing_docs`,
`clippy::pedantic`) is not repeated here: it comes from the root
`[workspace.lints]` table through each crate's `[lints] workspace = true`.

```rust
// When we build for MUSL static, use faster memory allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;
```

## The MUSL allocator: jemalloc (T1002)

musl's own `malloc` is slow, so the static MUSL build replaces it with
jemalloc, through the tikv crates (it was mimalloc until T1002; the
maintainer's rule is that a project using mimalloc switches to the tikv
jemalloc crates):

- **`tikv-jemallocator`** is the `#[global_allocator]`. It is declared only in
  binaries (`tui/src/main.rs`, and `gui/vix/src/bin/vix.rs` for the crates.io
  umbrella package), never in a library: two in one program fail to link.
- **`tikv-jemalloc-ctl`**, jemalloc's control and introspection API, is used
  by the library for the `--doctor` / Help → Run Diagnostics **allocator** row
  (`tui/src/allocator.rs`): on MUSL it advances jemalloc's statistics epoch
  and reports `stats.allocated` and `stats.resident`; on every other build
  the row names the system allocator. Both crates enable `stats`, which builds
  jemalloc with the statistics that row reads.
- Both are dependencies only under `[target.'cfg(target_env = "musl")'.dependencies]`
  (the workspace versions are in the root `Cargo.toml`), so other targets
  neither download nor build jemalloc's C code.
- **Licenses.** The crates are `MIT OR Apache-2.0`; the jemalloc C sources
  they bundle are BSD-2-Clause. Both are permissive, so they leave every
  binary license of `spec/license` in place and are allowed by `deny.toml`.
- **Building.** `tikv-jemalloc-sys` builds jemalloc with its own autoconf
  `configure` and `make` (not only `cc`), with the C compiler cargo's `CC_<target>`
  setting names. So a MUSL build host needs `make` and a musl C toolchain:
  `musl-tools` on the Ubuntu CI runners, `x86_64-linux-musl-gcc` from
  `.cargo/config.toml` on macOS (spec/rust-cargo-config-toml-musl).
  jemalloc is linked statically, so the binary stays static
  (`scripts/check-static-binary`).
