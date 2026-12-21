# Lessons from OpenEMR Rust

**Status:** research and advice (2026-12-21). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1074–T1080 in
[`tasks.md`](../../../tasks.md#run-oemr--lessons-from-openemr-rust-2026-12-21)
and the strategic summary is in
[`plan.md`](../../../plan.md#lessons-from-openemr-rust-assessed-2026-12-21).

*Sources: a read-only study of
[openemr-rust/openemr-rust](https://github.com/openemr-rust/openemr-rust) at
commit `e1a542e853d94d4272f8c7f2b517416cb75dd52f` (2026-12-21, after 0.1.3) and
its local `oauth-and-foundations` audit and test-timing notes at `38dd9ea`
(2026-12-07). Vix facts are from this repository at `821da468`. `openemr-rust`
is `GPL-3.0-or-later`: this page takes ideas only, no code, text, schema or
fixture.*

## What it is

OpenEMR Rust is a specification-driven rewrite of OpenEMR 8.6.0 (database schema
589, ACL 15) in Rust: Axum 0.8 and Axa 0.24 over `sqlx` 0.9 and PostgreSQL 19,
with a static SvelteKit 3 / Svelte 5 / Lily Design System clinical web app
([README](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/README.md),
[plan.md](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/plan.md)).
It is maintained by Vix's maintainer and follows the same specification-first
discipline as the sibling `openehr-rust` family. It is an application rewrite,
not an editor, so its lessons for Vix lie in FHIR/SMART authentication,
database transport verification and redaction, repository self-checks,
accessibility automation, fuzzing hygiene, and test-profile tuning.

| Fact | Evidence |
| --- | --- |
| Created 2026-12-05; public repository; `GPL-3.0-or-later` (matching OpenEMR 8.6.0); latest release `0.1.3` (2026-12-18) plus active FHIR write and search commits | [CHANGELOG](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/CHANGELOG.md) |
| Parity target: OpenEMR 8.6.0, schema 589, ACL 15 — 297 tables, 24 `gacl_*` tables, 100 standard REST routes, 136 FHIR R4 / US Core routes across 35 resource types | [spec index](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/index.md), [audit register](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/audit.md) |
| One Cargo workspace (Edition 2024, pinned 1.100.1, MSRV 1.98, `forbid(unsafe_code)`, `deny(missing_docs)`, `deny(missing_errors_doc)`, `deny(missing_panics_doc)`, `clippy::pedantic`, `[profile.release] overflow-checks = true`): `openemr-core`, `openemr-auth`, `openemr-schema`, `openemr-db`, `openemr-migrate`, `openemr-server`, and `openemr` | [Cargo.toml](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/Cargo.toml) |
| Two pnpm SvelteKit 3 / Svelte 5 / Lily Design System packages (`openemr-web` static UI separated from the back end by `W0.41`–`W0.45`, and the companion site `openemr-rust.github.io`) | [spec index](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/index.md) |
| OAuth 2 and SMART on FHIR (`AC4.74`–`AC4.186`, `FH7.1`–`FH7.313`): PKCE `S256` only, `private_key_jwt` (`RS384`, required on `client_credentials`, per-client `jti` replay records), `_revinclude=Provenance:target`, `_lastUpdated`, `If-Match`/`ETag` on `Task`, `405` `OperationOutcome` (`not-supported`) on declined writes | [oauth2.md](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/access/oauth2.md), [fhir spec](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/fhir/index.md) |
| 1,676 golden files recorded from containerized PHP OpenEMR 8.6.0, with `varies`, `unordered`, `newer`, `later`, and `differences.json` citing spec IDs | [golden README](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/openemr-server/tests/golden/README.md) |
| CI runs live PostgreSQL 19, MariaDB 11, disposable TLS PostgreSQL (`tls-postgres.sh`), `sqlx prepare --check`, `proptest` (`inputs_never_panic.rs`), 12 libFuzzer targets built and run 30 s each from committed seeds, `try-examples.sh`, `shellcheck --severity=warning`, `cargo deny check`, and `@axe-core/playwright` WCAG 2.2 AA in light and dark themes | [ci.yml](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/.github/workflows/ci.yml), [axe.mjs](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/openemr-rust.github.io/bin/axe.mjs) |

## What it does well

1. **SMART Backend Services and honest capability documents.** Discovery and
   the `CapabilityStatement` (`FH7.23`, `FH7.24`) advertise only capabilities
   the server enforces today (no unbuilt `launch-ehr` claims, issuer matched to
   ID tokens), and `client_credentials` requires asymmetric `private_key_jwt`
   (`RS384`) with per-client `jti` replay tracking
   ([oauth2.md](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/access/oauth2.md),
   [fhir spec](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/spec/fhir/index.md)).
2. **Automated WCAG 2.2 AA verification across both themes.** Every page listed
   in `sitemap.xml` is audited in Chromium under both `light` and `dark` themes
   ([axe.mjs](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/openemr-rust.github.io/bin/axe.mjs)),
   and every interactive app state (signed out, refused sign-in, signed in,
   MFA QR enrollment) runs `axe-core`
   ([a11y.spec.ts](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/openemr-web/e2e/a11y.spec.ts)).
   The spec (`W0.40`) is honest that `axe-core` covers only part of AA and
   does not check AAA.
3. **Strict database transport verification and allow-list redaction.**
   Production startup (`OS1.4`, `OS1.10`) rejects `sslmode=require` and
   `verify-ca` because neither verifies the hostname, and a live TLS harness
   ([tls-postgres.sh](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/scripts/tls-postgres.sh))
   proves `verify-full` accepts only a trusted SAN and rejects wrong host,
   wrong CA and plaintext servers. The 2026-12-07 audit (`38dd9ea`) also caught
   a classic URL-redaction bug: masking only the authority left `?password=`
   query parameters in stdout.
4. **Repository documents and shell scripts checked as code.** One test suite
   ([repository.rs](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/openemr-schema/tests/repository.rs))
   checks the crypto inventory against `Cargo.lock`, asserts each Markdown file
   has at most one `# ` title outside code fences, asserts audit findings are
   numbered without gaps and every `W-xx` reference resolves, and checks every
   `written:` range in the spec register. CI also runs `shellcheck` and executes
   every script in `examples/` against a booted server
   ([try-examples.sh](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/scripts/try-examples.sh)).
5. **Measured dev/test profile overrides for slow pure-Rust dependencies.**
   Setting `opt-level = 3` on pure-Rust crypto crates (`argon2`, `blake2`,
   `blowfish`, `sha2`, `sha-crypt`, and measured `pkcs5` in `38dd9ea`) cut the
   OAuth integration binary's median runtime from 70.8 s to 30.2 s (2.3x),
   while `[profile.release] overflow-checks = true` acts as a runtime backstop
   behind arithmetic lints
   ([Cargo.toml](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/Cargo.toml)).
6. **Per-push fuzz build with committed seeds and explicit oracle deltas.**
   Twelve libFuzzer targets build and run for 30 s each from committed seed
   corpora in CI so targets never bit-rot between weekly runs
   ([ci.yml](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/.github/workflows/ci.yml)),
   paired with `proptest` invariants
   ([inputs_never_panic.rs](https://github.com/openemr-rust/openemr-rust/blob/e1a542e853d94d4272f8c7f2b517416cb75dd52f/openemr-server/tests/inputs_never_panic.rs)).
   Every intentional departure from PHP OpenEMR is marked `Differs from OpenEMR`
   and recorded in `differences.json`.

## What Vix should adopt

Ranked by value over effort. A lesson becomes a requirement only through the
task and the spec that task changes.

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | `shellcheck --severity=warning` on `scripts/` in `scripts/check` and CI | Vix scripts carry `# shellcheck` directives, but no CI workflow or `scripts/check` step runs `shellcheck` | Medium: catches quoting and portability bugs in release, attest and check scripts | S | T1078 |
| 2 | Allow-list URL display redaction and `verify-full` TLS warning in `vix-db` | `crates/vix-db/src/connect.rs::url` encodes credentials and appends `sslmode`, leaving `require`/`verify-ca` unflagged for remote `production` connections; confirm no error or display path prints `?password=` | High: prevents silent MITM downgrade and query-parameter secret leaks | S | T1076 |
| 3 | Measure `[profile.dev.package.*]` `opt-level` and `[profile.release] overflow-checks` | `Cargo.toml` optimizes only `vix-i18n` in dev and sets no `overflow-checks = true` in release; slow pure-Rust crypto/parsing crates may dominate test runtime | Medium: faster tests and arithmetic-overflow safety net | S–M | T1077 |
| 4 | WCAG 2.2 AA `axe-core` pass in light and dark themes in `vixide.github.io` | `vixide.github.io/scripts/check-site.js` (T1063) checks links, hosts, `noopener`, three widths and console errors, with no automated accessibility audit | Medium: catches contrast, label and heading regressions on every site change | S–M | T1080 |
| 5 | Committed seed corpora and per-push fuzz compile check | `.github/workflows/fuzz.yml` runs 30 targets weekly on nightly; no PR/push check verifies all fuzz targets still compile after crate API changes | Medium: stops fuzz-target bit-rot and speeds weekly runs | M | T1079 |
| 6 | Read `CapabilityStatement` and SMART configuration before FHIR writes | `crates/vix-fhir/spec/index.md` notes the server's supported FHIR version and auth methods are not read from `CapabilityStatement` (left open in T807) | Medium: avoids blind writes and warns before hitting incompatible servers | M | T1075 |
| 7 | SMART Backend Services `private_key_jwt` (`RS384`/`ES384`) using `aws-lc-rs` | `crates/vix-fhir/spec/index.md` implements `oauth_client_secret` only; servers requiring `private_key_jwt` cannot be used (explicitly deferred in T812 until needed) | Conditional: unlocks real SMART Backend Services partners without `ring` | L | T1074 |

Already covered in Vix, so no new task:

- **Audit-decisions ledger** (T1049, [`spec/audit-decisions`](../../audit-decisions/index.md)) and **non-affiliation notice** (T1061, [`spec/trademarks`](../../trademarks/index.md)) are already done on `821da468`.
- **No `ring`, post-quantum TLS by default** (T954, T956, `tui/tests/post_quantum.rs`): Vix bans `ring`, `native-tls`, `openssl` and `openssl-sys` across all four workspaces and tests `X25519MLKEM768` in every TLS client's `ClientHello`, ahead of `openemr-rust`'s open `W-01`.
- **PHI memory-only tab lifetime** (T805, [`crates/vix-fhir/spec`](../../../crates/vix-fhir/spec/index.md)), **signed gate attestations** (T761), **SHA-pinned Actions** (T1066), **private-identifier and session-link guards** (T931, T1064), **single integration-test binary per crate** (T1057), **MCP secret redaction and request log** (T1067), and **headless example runner** (`scripts/run-examples`, T505).

Ideas to keep in a pocket, with no task until the need is real:

- **Golden-oracle `varies` / `unordered` / `differences.json` harness** if Vix widens external-oracle parity suites beyond T844's pinned Vim table.
- **Streaming wrapping-SHA-256 multiset table verifier** (`MG3.16`) if `vix-db` ever adds cross-engine table copy/import beyond table export.
- **FHIR `_revinclude=Provenance:target` grouping** in `vix-fhir`'s Bundle viewer when browsing provenance-annotated search Bundles.

## What Vix should not copy

1. **Any `GPL-3.0-or-later` code, schema, SQL or fixture.** Vix's libraries
   and default binaries carry Vix's five-way license
   ([`spec/license`](../../license/index.md)); `GPL-3.0-or-later` cannot enter
   permissive license choices.
2. **A server, database daemon or web back end.** Vix is a local/remote editor
   and client workbench (`vix-fhir`, `vix-hl7`, `vix-db`), not an EHR server.
3. **Retroactive `PREFIX.N` numbering across 150 crate specs.** Numbered
   requirement registers (`W0`, `AC4.74`, `FH7.313`) fit a greenfield
   standards/parity rewrite; Vix's crate-owned specs plus `check-docs` symbol
   checks (T894) and `tui/tests/spec_test_names.rs` (T920) already trace specs
   to code and tests without renumbering 150 crates.
4. **Letting `ring` back in by exception (`W-01`).** Vix already removed `ring`
   everywhere; T1074's asymmetric client assertions must use `aws-lc-rs`,
   already in `Cargo.lock`.

## Advice back to openemr-rust

Cross-pollination where Vix is ahead and `openemr-rust` can benefit:

1. **Reconcile local branch `oauth-and-foundations` (`38dd9ea`) and fix the
   2026-12-07 audit findings first.** Those notes document real migration and
   data-integrity defects (seeded-table overwrite, unmapped source columns
   silently omitted, `drop_all` on the caller's MySQL URL, `?password=` printed
   in stdout, non-transactional document insert deleting a live file, sequence
   mutation on rollback) that are not yet on GitHub `main` (`e1a542e8`).
2. **Close `W-01` by switching TLS to `aws-lc-rs`.** Axa, `axa-postgres-sqlx`
   and `lettre` pull in `ring`; Vix's `tui/tests/post_quantum.rs` shows how to
   test `X25519MLKEM768` directly on each client's `ClientHello` and prevent
   `ring` from returning across every workspace lockfile.
3. **Pin the golden oracle image by digest (`W-09`) and pin GitHub Actions to
   commit SHAs.** Floating `openemr:8.6.0` drifted to schema 591 `-dev`, and
   floating action tags run with workflow tokens (see Vix T1066).
4. **Fold multi-file integration tests into single `crates/<crate>/tests/main.rs` binaries.**
   `openemr-db` and `openemr-server` link one binary per file; Vix T1057
   folded 16 member crates to cut link time and disk usage.
5. **Add Vix's private-identifier/session-link scan and responsive site check.**
   Pair `axe.mjs` with a lightweight headless check for broken links, external
   hosts, `noopener`, sideways overflow and console errors (Vix T1063), and
   guard commits against private paths and assistant-session URLs (Vix T931,
   T1064).

## An honest comparison

| Area | OpenEMR Rust | Vix |
| --- | --- | --- |
| Purpose | Application rewrite of OpenEMR 8.6.0 (EHR server + web UI) | Keyboard-friendly terminal IDE and seven desktop GUIs |
| License | `GPL-3.0-or-later` | Five-way choice (libraries and default binaries; `vix-slint`/`vix-bui` `GPL-3.0-only`) |
| Rust toolchain and lints | Edition 2024, 1.100.1, MSRV 1.98, `forbid(unsafe_code)`, `pedantic`, `overflow-checks = true` in release | Edition 2024, 1.100.1, MSRV 1.98, `forbid(unsafe_code)`, `pedantic` |
| TLS / cryptography | `ring` exception (`W-01`), crypto inventory verified against `Cargo.lock` | `aws-lc-rs` everywhere, `ring` banned, `X25519MLKEM768` tested live |
| FHIR / healthcare | Server: 136 routes, OAuth 2 + SMART `private_key_jwt`, 1,676 golden files | Client: `vix-fhir` (R4, `oauth_client_secret`, lazy Bundles, `Retention::MemoryOnly`), `vix-hl7` (MLLP + mTLS) |
| Database | PostgreSQL 19 only (`sqlx` 0.9, offline `.sqlx` cache, `verify-full` enforced) | Multi-engine workbench (SQLite, PostgreSQL, MySQL via `sqlx` 0.9) |
| Quality gates | Live PG 19 + MariaDB 11, TLS test, `shellcheck`, per-push fuzz, `axe-core`, golden replay | `scripts/check`, signed `scripts/attest`, 3 forges, smell ratchet, `check-docs`, `check-site.js`, T1057 single test binaries |
| Maturity | Created 2026-12-05, `0.1.3` (research, not for real patient data) | `3.4.0`, 150+ member crates, published releases |
