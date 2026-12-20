# Test and local CI optimizations

How Vix keeps the inner edit and push loops fast without weakening the landing
gate ([`scripts/check`](../../../scripts/check)), clean-room isolation
([`scripts/clean-room.sh`](../../../scripts/clean-room.sh)), or attestation
requirements ([`scripts/attest`](../../../scripts/attest)).

See [`spec/local-ci`](../../local-ci/index.md), [`spec/test`](../../test/index.md),
and [`spec/ci`](../../ci/index.md) for the surrounding CI and testing design.

## The four gate tiers

`scripts/check [--tier smoke|fast|push|full] [--scope all|changed]` provides
four nested local tiers. Only `full` qualifies for `scripts/attest` and
releases.

| Tier | Checks run | When to use |
| ---- | ---------- | ----------- |
| `smoke` | Clean-room env + hermetic XDG dirs; `scripts/identifier-scan`; `scripts/check-docs` only when docs, specs, or site files changed (or in full smoke); `scripts/test-impact --direct` (skipped with 0 Cargo calls when no workspace-crate, root, or gate file changed); when crates are affected: `cargo fmt --all --check`, `cargo clippy <scope> -- -D warnings`, and `cargo nextest run --profile smoke --lib <scope>` (or `cargo test --lib <scope>` when `cargo-nextest` is absent or `VIX_NEXTEST=0`). | Rapid local feedback during an edit loop (`make smoke`) |
| `fast` | `scripts/identifier-scan`, `cargo fmt --all --check`, `cargo clippy <direct> --all-targets -- -D warnings`, and `cargo test <closure>` covering changed crates and all transitive workspace dependents (`scripts/test-impact`). | Before committing crate changes (`make test-changed`) |
| `push` | Whole-workspace `fmt`, `build`, `clippy --all-targets`, full test suite (`nextest` + doc tests off macOS, or `cargo test`), `cargo doc`, generated reference docs and man page, `scripts/smell-ratchet`, `scripts/check-docs`, and all `scripts/test-*` suites. | Pre-landing verification |
| `full` | `push` plus feature combinations (`--no-default-features`, `syntax-all`, `cowork`, `jupyter`, `matrix`, `ai-agents`, `cargo hack --each-feature`), headless examples + chaos smoke, `cargo-semver-checks`, packaging templates, desktop GUIs (`gui/`), and per-binary license checks. | Landing and release attestation (`make check`, `scripts/attest`) |

### `smoke` tier rules

1. **Zero Cargo invocations on docs-only changes.** When `VIX_IMPACT_BASE` or
   the merge base with `main` exists and every changed file lies outside
   workspace crates and root toolchain/lint/gate files (`docs/`, `spec/`,
   `agents/`, `vixide.github.io/`, top-level Markdown, `llms.txt`, `llms.json`,
   `CHANGELOG.md`), `--tier smoke` skips `scripts/test-impact`, `cargo fmt`,
   `cargo clippy`, and `cargo nextest`/`cargo test` completely (`0` Cargo calls).
2. **Direct-crate scope only.** When Rust crates change, `scripts/test-impact
   --direct --format flags` selects only the directly changed crates (`-p ...`),
   or `--workspace` when a root manifest, lockfile, toolchain/lint config,
   `scripts/check`, or `scripts/test-impact` changed (or no base exists).
   `VIX_IMPACT_BASE=<ref>` compares against `<ref>` instead of the merge base
   with `main`.
3. **Nextest `smoke` profile.** `.config/nextest.toml` defines
   `[profile.smoke]` with `retries = 0` (preserving Vix's zero-retry flake
   policy), `fail-fast = true`, `slow-timeout = { period = "30s", terminate-after = 6 }`,
   `status-level = "fail"`, and `final-status-level = "slow"`. It runs `--lib`
   unit tests only; when `cargo-nextest` is missing or `VIX_NEXTEST=0`,
   `scripts/check --tier smoke` falls back to `cargo test --lib <scope>`.
4. **Targeted docs check.** `scripts/check-docs` runs in `--tier smoke` only
   when Markdown/docs/spec/site/skill files changed (`VIX_SMOKE_DOCS=1` forces
   it) or when `scope` is `--workspace`. `scripts/check-docs`'s CSpell pass
   uses `git ls-files --cached --others --exclude-standard` when inside a git
   checkout so git-ignored local scratch files outside the repo tree do not
   break local doc checks while every tracked or unignored `.md` file is checked.

## Clean-room isolation and `kache` avoidance

`scripts/check` always sources `scripts/clean-room.sh` (`vix_clean_room`) across
all four tiers (`smoke`, `fast`, `push`, `full`). Unless `VIX_CLEAN_ROOM=0` is
explicitly set to opt out, it strips `kache` and `sccache` from `PATH`,
clears `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`CARGO_BUILD_RUSTC_WRAPPER`,
pins `RUSTDOC=rustdoc`, removes wrapper `CARGO_TARGET_*_RUNNER` variables, and
sets `HOST_CC=cc` and `HOST_CXX=c++` so daemon-protocol errors or stale cache
objects cannot produce false passes or failures.

## 4-mirror `pre-push` stamp deduplication

`origin` pushes to four forge URLs (GitHub, GitLab, Codefloe, Codeberg), so
Git invokes `scripts/hooks/pre-push` up to four times per `git push`.

- `scripts/secret-scan-history`, `scripts/identifier-scan --history`, and
  `scripts/attest --verify` **always** run on every push and every ref.
- `refs/heads/main` and `refs/tags/*` **always** require a valid full-tier
  attestation (`VIX_ALLOW_UNATTESTED=1` never applies).
- For unattested non-`main` branch pushes (`VIX_ALLOW_UNATTESTED=1`) where the
  pushed commit is `HEAD`, `scripts/hooks/pre-push` selects
  `VIX_PRE_PUSH_TIER=smoke|fast` (defaulting to `fast` for T833
  compatibility) and caches a passing run in
  `$(git rev-parse --git-dir)/vix-pre-push.stamp` keyed by
  `HEAD|tier|dirty_sig` (covering staged, unstaged, and untracked working-tree
  state). Subsequent mirror invocations for the same push reuse the stamp; any
  working-tree edit, tier switch, new commit, or `VIX_PRE_PUSH_NO_CACHE=1`
  invalidates or bypasses it.

## Deferred checks matrix

`--tier smoke` is strictly a fast pre-flight loop and never replaces `--tier
fast`, `--tier push`, `--tier full`, or forge CI:

| Deferred check | Where it runs |
| -------------- | ------------- |
| Transitive-dependent crate tests (`test-impact` closure) | `--tier fast`, `--tier push`, `--tier full`, CI `check` |
| Integration binaries (`--test`), PTY/tmux tests, doc tests | `--tier fast` (scoped), `--tier push`, `--tier full`, CI `check` |
| `cargo build --workspace --all-targets`, `cargo doc -D warnings`, reference docs, man page, `scripts/smell-ratchet`, all `scripts/test-*` suites | `--tier push`, `--tier full`, CI `check` / `scripts-tests` |
| Feature combos (`cargo hack --each-feature`, `--no-default-features`, `syntax-all`, `cowork`, `jupyter`, `matrix`, `ai-agents`), headless examples + chaos, `cargo-semver-checks`, packaging, desktop GUIs (`gui/`), license check | `--tier full`, scheduled/tag forge CI |
| Cross-OS matrix (`macos-latest`, `windows-latest`), MSRV (`N-2`), `cargo-deny`, `lychee` link check, fuzzing, `cargo-mutants` | Forge CI workflows (`.github/workflows/`, `.forgejo/workflows/`, `.gitlab-ci.yml`) |

## Measured timings (Apple Silicon macOS, clean room)

Measured on `/usr/bin/time -p` with `vix_clean_room` active (`kache` stripped):

| Check | Before / Baseline | After / `--tier smoke` | Notes |
| ----- | ----------------- | ---------------------- | ----- |
| Clean `HEAD` (`scripts/check --tier fast` vs `--tier smoke`) | `7.51s` real (`3.46s` user, `0.32s` sys); warm rerun `4.07s` real (`3.70s` user, `0.33s` sys) | `1.98s` real (`1.70s` user, `0.29s` sys) | Baseline `fast` ran `cargo fmt --all --check` (`2s`–`6s`); `smoke` ran `identifier-scan` only (`0` Cargo calls) |
| Docs-only smoke (`VIX_SMOKE_DOCS=1 scripts/check --tier smoke`) | `3.24s` real (`3.18s` user, `0.45s` sys) for `check-docs` alone (`fast` also runs `cargo fmt`) | `5.48s` real (`5.62s` user, `0.67s` sys) | Runs `identifier-scan` + `check-docs`; skips `test-impact`, `cargo fmt`, `cargo clippy`, `cargo nextest` (`0` Cargo calls) |
| Crate-scoped (`vix-git`, 92 lib tests) | `fast` runs `--all-targets` clippy + transitive tests | `2.03s` clippy (`3.71s` user, `0.56s` sys) + `0.93s` nextest `smoke` (`0.99s` user, `0.74s` sys; `0.286s` suite) | `cargo test --lib` warm: `0.38s` real (`0.40s` user, `0.36s` sys) |
| Crate-scoped (`vix-editor-core`, 382 lib tests) | `fast` runs `--all-targets` clippy + transitive tests | `2.02s` clippy (`4.39s` user, `0.83s` sys) + `3.10s` nextest `smoke` (`11.06s` user, `1.63s` sys; `2.491s` suite) | `cargo test --lib` warm: `2.74s` real (`9.03s` user, `0.12s` sys) |
| Self-tests (`scripts/test-smoke-and-hooks`, 43 checks) | n/a (new) | `5.36s` real (`2.73s` user, `2.22s` sys) | Stubbed `cargo`/`nextest`/`check-docs`, temp git repo + 4-mirror hook test |

Note: on macOS, `cargo-nextest` pays per-process OS scanning overhead, so for
single small crates warm `cargo test --lib` can be slightly faster in wall time
than `cargo nextest run --profile smoke --lib`; `--tier smoke` still uses
`[profile.smoke]` when `cargo-nextest` is available for fail-fast process
isolation, with `VIX_NEXTEST=0` available to force `cargo test --lib`.

## Traps

- In POSIX `sh` (macOS `/bin/sh`), prefixing a shell function call with
  `VAR=val fn` can keep `VAR` exported in the caller's environment; pass
  per-invocation overrides through `env VAR=val cmd` (T833, found while
  writing `scripts/test-smoke-and-hooks`).
- `scripts/test-attest` invokes `scripts/hooks/pre-push` repeatedly against the
  same `HEAD` and clean tree, so its uncached multi-ref and injected-failure
  checks pass `VIX_PRE_PUSH_NO_CACHE=1` (T761, T833).
