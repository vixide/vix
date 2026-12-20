# Lessons from Osiris

**Status:** research and advice (2026-12-20). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1059–T1062 in
[`tasks.md`](../../../../tasks.md#run-osi--lessons-from-osiris-2026-12-20) and the
strategic summary is in
[`plan.md`](../../../../plan.md#lessons-from-osiris-assessed-2026-12-20).

*Sources: a read-only look at
[tuancris/osiris](https://github.com/tuancris/osiris) at commit `dfbd283`
(2026-12-20, version 0.2.2), read through the GitHub API as data (nothing from
it was built or run). Every file link below is pinned to that commit. Vix facts
are from this repository at `1cb7e69f`. Osiris is Apache-2.0: this page takes
ideas only, no code, no plugin interface text and no icons.*

## What it is

Osiris is "a native Rust IDE for the whole trip from HTTP request to SQL
query": a JetBrains-style desktop IDE whose window is drawn with AppKit and Core
Graphics on macOS and Win32 and Direct2D on Windows, "without Electron or a
WebView" ([README](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/README.md)). Its NOTICE says it is **derived from
[OpenIDEA](https://github.com/l0ng-ai/openidea)**: the Rust backend crates, the
language definitions, the Java helpers and the plugin interfaces come from
OpenIDEA, and only the native user interface is its own
([NOTICE](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/NOTICE)). Vix has already studied OpenIDEA
([`spec/lessons/openidea`](../../openidea/index.md)), so this page covers what
is new, and does not count the backend twice.

| Fact | Evidence |
| --- | --- |
| Repository created 2026-12-19; first commit "Initial commit: Osiris" 2026-12-12; 40 commits, all by one account; 2 stars; three releases (0.2.0, 0.2.1, 0.2.2), all on 2026-12-19 | GitHub API |
| About 34 MB of Rust source (GitHub language API), mostly the inherited `crates/ide-*` (about 45 crates) | [Cargo.toml](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/Cargo.toml) |
| macOS: Universal DMG, ad-hoc signed, **not notarized**, and the README says so and gives the SHA-256 check; Windows: per-user NSIS installer; no Linux build | [README](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/README.md) |
| Apache-2.0; NOTICE credits OpenIDEA, the IntelliJ Platform (icons, svn test data) and the VS Code Chinese language pack; one line says it is not affiliated with JetBrains and that IntelliJ is JetBrains' trademark | [NOTICE](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/NOTICE) |
| Plugins are sandboxed WebAssembly components (wasmtime, WASI preview 2); the API is 35 `.wit` files at `osiris:plugin@1.23.0`; a plugin that only adds themes, icons, languages or menus needs no code | [plugins/README.md](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/plugins/README.md), [plugin.wit](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/wit/plugin.wit) |
| Agents: tasks board, one Git worktree per agent, handoff between providers, a swarm board, cron jobs; ACP and native Claude, Codex and Copilot adapters | [README](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/README.md), [handoff.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-agent/src/handoff.rs) |
| Self-reported launch numbers: 132.2 ms median to the first visible window and 37.4 MiB physical footprint after 3 s (Mac mini M4, five launches of one project); Windows 255–304 ms and 43.5–45.0 MiB working set over six projects | [README](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/README.md), [docs/benchmarks](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/docs/benchmarks/README.md) |
| Settings Sync over WebDAV: one file per category, `If-Match` with the ETag so another computer's change is never overwritten blindly, and a snapshot of the last sync as the merge base | [settings_webdav.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-host/src/settings_webdav.rs) |
| Portable install: an `osiris.properties` next to the executable sets only the four data-folder variables; the environment wins | [data_dirs.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-host/src/data_dirs.rs) |
| Release profile: speed (`opt-level = 3`) for the editor, rendering, text, tree-sitter, Git and regex; size (`"s"`) for the plugin compiler, database drivers, SSH, HTTP and keychain code; thin LTO because fat LTO ran out of memory on 16 GB runners; `panic = "unwind"` so a panic fails one task | [Cargo.toml](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/Cargo.toml) |

## What it does well

1. **Every command declares where it may run, once.** A backend command
   carries `#[command(trust = always | outside_restricted | trusted)]`; the
   macro refuses to compile without it, and `compile_fail` doctests show each
   mistake ([ide-command](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-command/src/lib.rs),
   [catalogue.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-host/src/catalogue.rs)). Trust decisions
   belong to the user: "Project settings never grant trust"
   ([trust.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-host/src/trust.rs)).
2. **A deny policy that can only say no.** The agent command policy has block
   and allow patterns, and `widens_access` marks a request that grants more
   than running its command (network access): the policy may block such a
   request "but never approves it". A title is free text the agent writes, so
   only the structured command is matched
   ([security.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-agent/src/security.rs)).
3. **A plugin package is checked the way install checks it.**
   `osiris-plugin check` validates the manifest, every contribution and the
   component, and prints what the user will be asked to grant; `link` loads a
   folder in place, so the edit loop is build, then Reload. Released API
   versions "only grow", with a compatibility test behind the promise
   ([plugins/README.md](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/plugins/README.md),
   [api_compat.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-plugin/tests/api_compat.rs)).
4. **Published numbers come with their conditions.** The benchmark page names
   what the timer starts and stops on, what it leaves out (indexing, language
   servers, child processes), keeps the 6.77 s first launch it could have
   dropped, says "do not add the two columns" for the two memory metrics, and
   pins every project to a commit with a replay recipe
   ([docs/benchmarks](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/docs/benchmarks/README.md)).
5. **Releases explain themselves in the product.** `WHATS_NEW.md` is both the
   body of each GitHub release and the in-app tab shown once after an upgrade
   ([WHATS_NEW.md](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/WHATS_NEW.md)).
6. **Shared stores take a file lock, not a convention.** Every opener holds a
   shared lease on the agent store; only the first, which gets the exclusive
   lock, may sweep checkpoints older than 30 days before publishing tasks, then
   drops to shared
   ([checkpoint_retention.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-agent/src/checkpoint_retention.rs)).
7. **Duplicate background scans collapse.** A `Singleflight` with an epoch
   makes concurrent callers of an expensive scan (run configurations, Git
   status) share one run, and an invalidation mid-flight causes one fresh rerun
   ([singleflight.rs](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/crates/ide-host/src/singleflight.rs)).

## What Vix should adopt

Ranked by value over effort. A lesson becomes a requirement only through the
task and the spec that task changes.

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | One table says which actions need a trusted workspace; a test fails when an action has no entry | `App::workspace_trusted()` is called at each site that needs it (`tui/src/app/acp.rs`, `http.rs`, `jupyter.rs`, `native_agents.rs`, …); nothing lists the actions or fails when a new one forgets. Not every action was checked (**probe** first) | Medium-high: a missed gate is a security bug, not a style problem | M | T1059 |
| 2 | Optimize hot crates for speed and the rest for size | `[profile.release]` is `opt-level = "z"` for everything (`Cargo.toml`); `[profile.bench]` is 3, and `docs/performance` says so. Published bench numbers therefore describe a build Vix does not ship | Medium: a measured trade, perhaps a free speedup | S | T1060 |
| 3 | A non-affiliation line where another product's mark is named | `spec/trademarks` covers Vix's own marks only; no page says Vix is unaffiliated with the products it compares itself to or imports settings from (searched `not affiliated`, `trademarks of`) | Low effort, real legal hygiene | S | T1061 |
| 4 | A deny-only policy for agent permission requests | Vix never declines a request on its own ("nothing is ever answered without a key press", `spec/ai-agents/providers.md`); that is a deliberate rule, so this needs the maintainer | Unknown until decided | S | T1062 |

Already like Vix, so nothing to do: code-injection environment variables are
refused for plugin-supplied environments (`vix-project-env`); per-test kill
timers in nextest (`.config/nextest.toml`); replayed agent transcripts as
fixtures (`vix-acp`); cold and warm numbers kept apart and raw JSON kept
(`docs/performance`); `panic` unwinds in the dist build; a What's New in the
welcome panel; `lto = "thin"` for a reason Vix also wrote down.

Ideas to keep in a pocket, with no task until the need is real:

- **Singleflight with an epoch** for `refresh_git` and project scans, if a
  profile shows the same scan running twice at once. Not shown today.
- **Shared and exclusive file leases** when Vix first prunes a store several
  instances share (`.vix/` state, Cowork sessions).
- **ETag `If-Match` and a last-sync base snapshot** if the ide-parity "settings
  sync" row is ever built; a Git remote may be simpler for Vix's users.
- **`check` and `link` for scripts**, if Rhai scripts or plugins gain a
  package format.

## What Vix should not copy

1. **A hand-drawn native toolkit per operating system.** Osiris draws every
   pixel twice (AppKit and Win32) and has no Linux build. Vix has one core
   library under a terminal UI and seven GUI front ends; a toolkit of its own
   would cost more than it saves.
2. **A look-alike of another product's interface and icons.** Osiris ships
   IntelliJ's icon set and needs a NOTICE and a disclaimer to do it. Vix has
   its own identity; only the disclaimer (T1061) is worth taking.
3. **Giant files.** the agent crate's `lib.rs` is 454 KB, its `tests.rs` 476 KB and the
   host crate's `project.rs` 221 KB. Vix's smell ratchet (T995) exists to stop
   this.
4. **Design documents that outlive the design.** [Its product document](https://github.com/tuancris/osiris/blob/dfbd283ec31fca6f7c29b3952c778fe25b5198aa/design/PRODUCT.md) still
   says the IDE is "a Tauri desktop app" with a React front end, a WebKit
   floor and a Chinese translation rule, and quotes 0.9 s against 3.1 s and
   169 MB against 2011 MB; the README says there is no WebView and quotes 132 ms
   and 37 MB. The plugin README's install command points at
   `osiris-ide/osiris`, not the repository it sits in. Vix's spec-first rule
   (change the spec when intent changes) is the defense; a second hand-written
   product document is the thing to avoid.
5. **Numbers that cannot be compared.** The macOS test runs small programs on
   one machine; the Windows test opens six source trees on another; the README
   says the two are not comparable, which is honest, but a reader still sees
   two headline figures from different workloads. Vix's T900 rule (no comparison number
   without the machine, versions, cache state and run count beside it) is
   stricter and should stay so.

## Risks

- **Provenance.** Most of the code is OpenIDEA's. Anything attractive here may
  be an OpenIDEA idea already weighed on the OpenIDEA page; credit and check
  there first.
- **Age and evidence.** Created four days before this study, one author, 2
  stars, three releases in one day, about 34 MB of source in 40 commits. Treat
  every claim as a claim: none of its numbers was reproduced here.
- **Licence.** Apache-2.0 with a NOTICE. Ideas only; no text, interface
  definition, icon or fixture was copied into Vix.
- **My reading.** I read the files named above, not the whole tree. Where a
  Vix fact says **probe**, it is a search result, not a proof.

## An honest comparison

| Area | Osiris | Vix |
| ---- | ------ | --- |
| Surface | Two native desktop apps | A terminal editor and seven GUIs |
| Languages and tools | 60+ languages; debug adapters for Java, JavaScript, Python, PHP, Go, Rust, C and C++, Swift and C#; Docker, SSH, databases | Language servers, DAP, Docker, SSH, a database workbench |
| Plugins | Sandboxed WebAssembly, capability grants | Rhai scripts, an MCP server, agent client plugins |
| Agents | Board, worktrees, handoff, swarm, cron | Cowork, ACP, handoff, MCP |
| Trust | Per-command class in the type system | Per-feature checks at call sites (T1059) |
| Start-up | 132 ms to a window (self-reported) | Different thing measured: first editable frame, in a terminal |
| Quality gate | Nextest overrides; one workflow, which builds the macOS DMG (no test workflow in the tree) | `scripts/check`, three forges, smell ratchet |
| Age | Days | Several published releases (3.3.0 on crates.io) |
