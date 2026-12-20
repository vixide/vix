# Lessons from SozoIDE

**Status:** research and advice (2026-12-20). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1063–T1069 in
[`tasks.md`](../../../../tasks.md#run-sz--lessons-from-sozoide-2026-12-20) and the
strategic summary is in
[`plan.md`](../../../../plan.md#lessons-from-sozoide-assessed-2026-12-20).

*Sources: a read-only look at
[vritik246800/SozoIDE](https://github.com/vritik246800/SozoIDE) at commit
`08e9fb8` (2026-12-13, version 0.9.5), read through the GitHub API as data
(nothing from it was built or run). Every file link below is pinned to that
commit. Vix facts are from this repository at `e27c0e8b`; a fact marked
**probe** is a search result, not a proof. SozoIDE is Apache-2.0: this page
takes ideas only, no code.*

## What it is

SozoIDE is "a whole IDE inside your terminal, in one binary called `sozo`":
an editor with IntelliSense and a debugger, up to three terminals, Git, a SQL
client, an MCP server for AI command-line agents, and build and run keys, drawn
in the colors of the user's own terminal theme
([README](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/README.md)). It is the closest peer to Vix after
[TTT](../../ttt/index.md): the same idea (a terminal IDE with the keys of a
desktop one), the same language, the same three desktop systems.

| Fact | Evidence |
| --- | --- |
| Created 2026-10-24; 156 commits, 149 by one author and 7 by Dependabot; 6 stars, 0 forks; version 0.9.5 (2026-12-13) | GitHub API |
| About 3.1 MB of Rust source; ratatui, crossterm, git2, portable-pty, rmcp, keyring; one binary on Windows, macOS (Apple silicon only) and Linux, x86_64 and ARM64 | [Cargo.toml](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/Cargo.toml) |
| Apache-2.0 | [LICENSE](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/LICENSE) |
| Native installers built and **installed on their own system** before release (MSI per user, DMG, deb, rpm, tar.gz), with `SHA256SUMS.txt` and a build provenance attestation per file; not code-signed, and the README says so | [README](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/README.md), [Release workflow](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.github/workflows/release.yml) |
| An MCP server over stdio (`sozo --mcp`) with ten tools; reads work with the IDE closed, writes and runs go back to the open IDE, which shows what will happen and waits for Enter; agents are **off in every folder** until the user turns them on, with an environment switch that keeps them off everywhere | [README](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/README.md), [guard.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/src/agents/guard.rs) |
| Five roles (architect, backend, frontend, testing, reviewer) as MCP servers whose permissions the server enforces whatever the client says; none deletes, installs, pushes or reaches the network | [roles.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/src/agents/roles.rs) |
| Notes for later tasks kept in `.sozo/knowledge/`, written only after the user's Enter, "a planted note would be an instruction that stays" | [knowledge.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/src/agents/knowledge.rs) |
| Help has a Tools tab: language servers, debuggers, database servers and more, installed, updated or removed through the system's package manager, each after the command is shown and Enter is pressed; `installed.toml` records what it installed, so it offers to uninstall only that | [README](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/README.md) |
| Tests: more than 300, on three operating systems, some driving the real binary through a real pseudo-terminal; nextest with no retries and JUnit failures turned into run annotations; screens checked against reviewed insta snapshots | [ci.yml](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.github/workflows/ci.yml), [nextest.toml](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.config/nextest.toml) |
| Source rules as tests: every external program the code starts is in an inventory (a count per file, a table in SECURITY.md); no lock or channel can bring the app down; no file grows past its limit | [source_rules.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/tests/source_rules.rs) |
| Performance budgets as a test: first frame, key to frame, opening 20,000 lines, searching 10,000 files, each the measured time plus 20 %, **scaled by a fixed piece of work** (sorting 300,000 numbers) against the machine that set them, so a slower runner gets more time and never a faster one less | [budgets.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/src/budgets.rs) |
| The website is built from captures of the real binary: a script runs it in a container on a demo project with fixed Git dates and turns the ANSI output into data for the page; a checker opens every built page in headless Chrome at 320, 390 and 1440 px | [capture.sh](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/site/scripts/capture.sh), [check-site.mjs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/site/scripts/check-site.mjs) |
| Release hygiene scripts: a reproducible-build check (two copies of the source in different folders must give the same SHA-256), a check that every download link on the site serves the new version (using HEAD, since GitHub counts every GET as a download), a check that the tag equals `Cargo.toml` and is a commit of `main` | [reproducible.sh](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/packaging/reproducible.sh), [check-downloads.sh](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/packaging/check-downloads.sh) |
| Local hooks: no commit on `main`, no secrets, personal paths or local files, and no commit message with a link to an AI assistant's private session (a `Co-Authored-By` line is fine); the hook has its own test in a throwaway repository | [pre-commit](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.githooks/pre-commit), [commit-msg](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.githooks/commit-msg), [hooks.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/tests/hooks.rs) |
| Third-party GitHub Actions pinned to a commit with the version beside it, "moved by hand, after 7 days"; branch rulesets kept in the repository as JSON | [ci.yml](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.github/workflows/ci.yml), [main.json](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/.github/rulesets/main.json) |

## What it does well

1. **The agent surface is closed by default and audited.** Nothing from a file,
   an MCP server or the agent is an instruction to the editor. Secrets are
   removed from answers by content patterns (private keys, cloud and GitHub
   tokens, `password=` assignments), every request goes to a local audit log
   that only the user can read, and the log never holds file contents. There is
   no "allow all": each write names the file and the number of lines, each run
   names the folder and the commands, and waits for Enter
   ([guard.rs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/src/agents/guard.rs)).
2. **The IDE listens on no network port.** The agent reaches the open editor
   through a Unix socket in a folder only the user can open (a named pipe on
   Windows) and a random token that only the IDE's own terminals receive, and
   the MCP library is built without its HTTP features so that a check can
   prove it ([Cargo.toml](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/Cargo.toml)).
3. **Release checks that look at what users get.** A package is installed on
   its own system before it is published, then every link on the website is
   fetched to see which version it serves.
4. **A site check that is a test.** It fails on a link that does not exist, a
   request to a host outside an allowlist, a new-tab link without
   `rel="noopener"`, sideways scrolling at three widths, or a console error
   ([check-site.mjs](https://github.com/vritik246800/SozoIDE/blob/08e9fb845e30047abb1ad50aab0a41aff1eb9e3f/site/scripts/check-site.mjs)).
5. **Budgets that survive a slow runner.** The calibration trick lets a
   timing test be a gate on shared CI machines, which Vix has decided it
   cannot be today.
6. **Small, private-by-construction habits.** A commit-message hook, a test
   for the hook, and a crash test that checks `crash.log` holds no project
   path.

## What Vix should adopt

Ranked by value over effort. A lesson becomes a requirement only through the
task and the spec that task changes.

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | A site checker: links, hosts, `noopener`, three widths, console errors | `vixide.github.io/scripts` has `check-i18n`, `check-jsonld`, `sync-demos`, `copy-lily-themes` and `svelte-check`; nothing opens the built pages (**probe**: listed the folder) | High: the site is the first thing a visitor sees, and the 2026-12-20 redesign was checked by a build and one screenshot | S–M | T1063 |
| 2 | No private assistant-session links in commit messages or files | `scripts/identifier-patterns` and `scripts/hooks` have no such pattern (searched `claude.ai/code/session`, `Claude-Session`); Vix's own commits use only the `Co-Authored-By` trailer | Medium: a leak of a private link into a public history cannot be undone | S | T1064 |
| 3 | Build provenance attestations for release files, and a documented `gh attestation verify` | `scripts/attest` attests the local gate; release archives carry no provenance (**probe**: searched `attest-build-provenance`, `github-attestations`) | Medium: a supply-chain claim anyone can verify | S | T1065 |
| 4 | Third-party Actions pinned to commits | 173 `uses:` lines in `.github/workflows`, none pinned to a commit (counted); some files are generated by cargo-dist | Medium: a moved tag runs with the repository's token | M | T1066 |
| 5 | Secrets removed from what an MCP client reads, and an audit log of requests | `vix --mcp` refuses files by **name** (`.env`, `*.pem`, …, `spec/mcp-server`); no content filter and no request log found (**probe**) | Medium: a secret pasted into an ordinary file still reaches the client | M | T1067 |
| 6 | Calibrate timing budgets against a fixed piece of work | T901 budgets are read from a saved Criterion run on a quiet machine and "never run in scripts/check or CI" | Medium: turns an advisory number into a check | M | T1068 |
| 7 | A Tools panel that installs language servers and debuggers after showing the command | Vix names a missing tool and where to get it (3.3.0); it installs nothing | Possibly high for the first hour (`vix-core-ux-before-breadth`), but it runs package managers, perhaps with `sudo` | L | T1069 (decision) |

Already like Vix, so nothing to do: the inventory of programs the code may
start (`tui/tests/spawn_sites.rs`, [`spec/external-programs`](../../../external-programs/index.md));
nextest with no retries; a smell ratchet on file size (T995); a
language-server smoke check (`scripts/language-smoke`); a release verification
script (`scripts/verify-release`); a crash-report spec
(`spec/crash-reports`); folder trust before project code runs;
reviewed screen snapshots.

Ideas to keep in a pocket, with no task until the need is real:

- **JUnit failures as run annotations** (a small awk step), useful when a CI
  log does not open.
- **A reproducible-build check** of two source copies in different folders;
  `.github/workflows/security.yml` matched a search for reproducible builds, so look there first.
- **Role servers** (`--mcp --role reviewer`) whose permissions the server
  enforces, if Vix's MCP server ever gains write tools beyond T1053's
  suggestions.
- **Site captures as data** (ANSI to JSON, drawn in the page) in place of GIFs:
  smaller, selectable and themeable. Vix already ships `.cast` files and
  asciinema-player on `/demos/`.

## What Vix should not copy

1. **Counting installations through GitHub's download counter.** The first
   start fetches a tiny file so the public count goes up. It sends nothing
   else, and it can be switched off, but it is still a network call made
   without being asked. Vix has no telemetry and should say so plainly.
2. **A self-updater that runs `sudo` and an installer.** Vix is installed
   through package managers and Cargo; the maintainer owns that channel.
3. **No themes and no plugins.** SozoIDE draws with the 16 terminal colors
   and says there are no plugins. That suits a one-person project; Vix has
   themes, scripts and an MCP server and should keep them.
4. **Maintainer-private files.** Its hook keeps `Docs/`, `CLAUDE.md` and
   `AGENTS.md` out of the public repository. Vix's specs are the source of
   truth and are public.
5. **Breadth ahead of the first hour.** It plays video, draws 3D models and
   PDF pages, and renders Mermaid inside the terminal, at version 0.9. Vix's
   own rule (core UX before breadth) applies to Vix, not to it.

## Risks

- **Age and evidence.** Created seven weeks before this study, one author, 6
  stars. Its claims (300 tests, "a frame draws in under a millisecond", "a few
  tens of milliseconds a key") were not reproduced here.
- **Licence.** Apache-2.0. Ideas only; no code, text or fixture was copied.
- **My reading.** I read the README, the workflows, the hooks, the tests named
  above and the agent files, not the whole tree. A **probe** is a search
  result, not a proof.

## An honest comparison

| Area | SozoIDE | Vix |
| ---- | ------- | --- |
| Surface | A terminal app | A terminal app and seven GUIs |
| Languages and tools | Language servers, debugger, Git, SQL (SQLite, PostgreSQL, MySQL), media and PDF viewers | Language servers, DAP, Git and Jujutsu, a database workbench, Org mode, an HTTP client |
| Keys | One keymap, user-editable | Fourteen keymaps that switch live |
| Agents | MCP server with ten tools, roles, notes, audit log; agents are CLI tabs | MCP server (read-only, plus suggested edits), ACP, Cowork |
| Installers | Native packages for three systems, tested after install, not signed | dist archives, Homebrew, npm, Linux packages, Cargo |
| Trust | Per-folder trust and per-folder agent switch | Per-feature workspace trust (see T1059) |
| Quality gate | Three-system CI, hooks, security script, budgets test | `scripts/check`, three forges, smell ratchet |
| Age | Weeks | Several published releases |
