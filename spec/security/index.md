# Security

Vix keeps a formal security policy in the repo-root
[`SECURITY.md`](../../SECURITY.md), which GitHub, GitLab and CodeFloe each
show as the project's security policy. This spec says what the policy must
contain and how it stays true.

## Requirements

`SECURITY.md` has these sections:

- **Scope.** What is in scope (the `vix` command, every crate including its
  crates.io releases, the GUIs, every release channel, the CI and release
  workflows, the site) and what is not (dependencies, the external programs
  Vix runs, anything needing a trusted workspace or an already-compromised
  account, and the accepted risks).
- **Supported versions.** Only the latest release.
- **Reporting.** Two private channels: GitHub's private vulnerability
  reporting, and email, which works from all three forges and needs no
  account. What a report should include. No public issue.
- **Response targets.** Acknowledge in 7 days, triage with a CVSS v3.1
  severity in 14 days, fix critical and high within 30 days of
  confirmation, fix medium and low within 90 days. They are targets for a
  one-maintainer project, stated as such.
- **Disclosure.** Coordinated, with a 90-day default embargo; a GitHub
  security advisory (with a CVE when warranted); a RustSec advisory for a
  published crate; a **Security** entry in `CHANGELOG.md`; credit unless the
  reporter declines it.
- **Safe harbor** for good-faith research.
- **Threat model.** What is trusted, what is untrusted until the workspace is
  trusted, what is always untrusted, what Vix runs and when, what it sends on
  the network, and how it holds secrets.
- **Accepted risks**, each with the reason it is accepted.
- **Hardening**, including what is *not* done yet (release signing), so
  the policy never claims more than the project does.

"What happens next" links the incident-response playbook,
[`docs/incident-response.md`](../../docs/incident-response.md) (in the book
next to the threat model): who decides, triage into a draft GitHub advisory,
the fix in the advisory's temporary private fork, the patch release as
[`docs/release/index.md`](../../docs/release/index.md) makes it, telling users
(the GitHub advisory, RustSec, `CHANGELOG.md`, the release pages on all three
forges) and `cargo yank`. Every outward-facing step in it is marked
maintainer-only, as [`AI_STATEMENT.md`](../../AI_STATEMENT.md) requires, and
it adds no step the release process does not already have.

## Opened content never types

A terminal answers some control sequences by sending bytes on its input, and
a program reads them as key presses. Vim's
[GHSA-f7c2-f595-5frh](https://github.com/vim/vim/security/advisories/GHSA-f7c2-f595-5frh)
(CVE-2026-160591) let a modeline turn such replies into commands. Vix keeps
both halves shut (T1191):

- **A file cannot change what a key or a byte means.** Modelines and Emacs
  file variables set one buffer's layout and nothing else: no key code, binding,
  option or expression ([`vix-editorconfig`](../../crates/vix-editorconfig/spec/index.md#modelines)).
  Key bindings come from the user's own `keybindings.toml` and from scripts,
  and a repository's scripts load only in a trusted workspace.
- **A file cannot make the terminal reply.** No control character from a file,
  a file name or other outside text reaches the terminal. On screen, `ratatui`
  drops them from spans and strings and the text area shows C0 ones as pictures;
  `tui/tests/integration/terminal_safety.rs` fails if any screen cell holds one
  while it shows hostile files and file names, so a new way of drawing those
  that writes cells directly is caught (other views: T1193). Text printed
  outside the screen (`--notebook-text`) goes through
  `vix_jupyter_core::ansi::visible_controls`.
- **Text sent to the integrated terminal stays a paste.** `paste_bytes` drops
  every control character but tab, LF and CR
  ([`vix-terminal`](../../crates/vix-terminal/spec/index.md)).

The integrated terminal answers a program's DA1, DSR and CPR queries with
numbers only, never with text the program chose.

## Keeping it true

- Every claim in the threat model is backed by the owning crate's or topic's
  spec. A change that adds or moves a trust boundary (a new thing that runs
  project content, a new network peer, a new stored secret) updates
  `SECURITY.md` in the same change, the same way it updates its own spec.
- A reporting channel is listed only once it works. GitHub's private
  vulnerability reporting is enabled on `vixide/vix` (2026-11-17); check
  with `gh api repos/vixide/vix/private-vulnerability-reporting`. GitLab and
  CodeFloe have no equivalent, so email stays the channel that works
  everywhere.
- `docs/contributing-security.md` includes `SECURITY.md` into the book, so
  `SECURITY.md` links other files by absolute URL (the repository on GitHub,
  or the published book for a book page), never repo-root-relative, which
  breaks in the book; `scripts/check-docs` enforces it (T872). And
  [`docs/security-checklist.md`](../../docs/security-checklist.md) is the
  contributor checklist the policy points to.
- [`docs/threat-model.md`](../../docs/threat-model.md) is the detailed
  threat model: for each trust boundary (workspace trust, the authority slot
  and remote agent, language servers and debug adapters, Rhai scripts, MCP
  server mode, ACP agents, AI providers, database credentials, Cowork, IM,
  Jupyter kernels, crash reports, the HTTP client, the repository itself) its
  assets, entry points, existing mitigations with the files that enforce
  them, and open risks. It ends with the checklist for a new feature that the
  pull request templates (`.github/` and `.forgejo/`, kept identical by
  `tui/tests/code_lints.rs`) link. A change that moves a boundary updates it
  together with `SECURITY.md`.
- **No committed secrets.** `tui/tests/secret_scan.rs` reads every file
  `git ls-files` lists (working tree only: no history, no network, no
  external scanner) and fails on a high-confidence credential shape: a
  private key header, an AWS access key id, a GitHub classic or fine-grained
  token, a Slack token, an Anthropic key or an OpenAI-style key, each at its
  real length. Mentions and short fakes (`sk-ant-test`) do not match. A
  fixture that needs a full-length fake is allowlisted by path with a reason,
  and an allowlist entry that no longer matches fails. Binary files and
  files over 16 MiB are skipped; without `git` the test is skipped with a
  note. It runs in under a second. The rules and the allowlist live in one
  file, `scripts/secret-patterns`, which the opt-in pre-commit hook
  (`make hooks`, [`spec/local-ci`](../local-ci/index.md)) also reads to scan
  each staged file before a commit, so the two cannot drift (T833). Its
  patterns use only the syntax a POSIX extended regular expression and the
  `regex` crate read the same way. The same file drives
  `scripts/secret-scan-history` (T832), which runs the rules over every line
  each commit added (default: all refs; or a `git log` revision range),
  reports commit, path, line and rule without the secret, and exits non-zero
  on a finding; the pre-push hook runs it over the commits a push adds
  ([`spec/local-ci`](../local-ci/index.md)). It is not part of `cargo test`
  and never rewrites history. On the forges, `scripts/ci secret-history`
  runs it over the whole fetched history on every push to `main`, every
  pull request and weekly (the `secret-history` job of each forge's security
  workflow, T832), and refuses a shallow clone, so a push from a clone
  without the hooks is still checked ([`spec/ci`](../ci/index.md)).
- **No private identifiers (T931).** A public repository holds no home
  paths, personal addresses, machine names, scratch paths or entries of the
  maintainer's private list. `scripts/identifier-scan` checks the tree at
  every tier of `scripts/check` and in CI, the staged files in the
  pre-commit hook and the commits a push adds in the pre-push hook; agents
  run it before each commit. It never prints what it matched. See
  [`spec/private-identifiers`](../private-identifiers/index.md).
- **Quarterly audit.** [`docs/threat-model.md`](../../docs/threat-model.md)
  ends with the checklist a quarterly security audit works through
  (advisories and licenses, dependency review, the history secret scan, the
  threat model and the file-system audit table, the hardening claims in
  `SECURITY.md`), and `SECURITY.md`'s Hardening section links it. The
  audit is a maintainer task, run by hand; its result is a dated line in the
  checklist's log.

## No network without the user (T891)

Vix opens no network connection, resolves no host name and listens on no
socket until the user starts a feature that does; it has no telemetry and no
update check (`SECURITY.md`, "Network"). Two checks keep that true, from
the [VSRustium lessons](../lessons/vsrustium/index.md) (lesson 6):

- **Every network site is listed.** `tui/tests/network_sites.rs` reads
  every Rust file of `tui/src` and each member's `src` in the `crates`,
  `gui` and `matrix` workspaces and fails on a file that can open a
  socket, resolve a name or use a network client (`TcpStream::connect`,
  `TcpListener::bind`, `UdpSocket::bind`, `ureq`, an `sqlx`
  `connect`, `zeromq`, `matrix_sdk`, `reqwest`, `tokio::net`,
  `to_socket_addrs`) and is not in its `ALLOWED` table, which gives each
  site what it connects to and the user action that starts it: the AI
  provider (an `ai.*` command), the HTTP and FHIR client
  (`tools.http_send`, `tools.http_fhir_request`), the database drivers and
  their SSH tunnel's loopback port (connecting a configured connection),
  HL7 (`tools.hl7_send`), IRC (`im.connect`), Cowork (`cowork.host`,
  `cowork.join`), Jupyter's loopback ports (`jupyter.start`) and the
  Matrix helper (connecting a Matrix account). Comments and `#[cfg(test)]`
  modules (inline, or a file declared as one, `#[path]` included) are
  skipped. A listed file that no longer opens anything fails too, so the
  list stays honest. Sites that reach the network through a child process
  (`ssh` for remote folders and tunnels, `git` and `jj` remotes, ACP
  agents, `kubectl`, container engines, `az`, the browser for a link) are
  spawn sites, guarded by `tui/tests/spawn_sites.rs`; its
  `THROUGH_A_PROCESS` table names each with its trigger and fails when one
  is missing from the spawn-site list. `vix --mcp` speaks MCP over stdio
  and opens no socket. A self-test runs the scanner on files in memory (a
  planted connection is found; a comment and a test module are not).
- **An idle session makes no request, measured from the outside.**
  `scripts/network-capture` (opt-in, run by hand) builds `vix` (or takes
  `--vix`), starts it in a 120 × 40 pseudo-terminal on a throwaway `HOME`
  and XDG directories, in a small git workspace, types nothing for
  `--seconds` (default 600), then quits it, and watches every process of
  the launched tree (the T887 sampler follows each fork): on macOS with
  `nettop` (every flow of every process once a second, kept for the tree's
  process ids), on Linux with `strace -f -e trace=connect,sendto,sendmsg,bind`
  (every attempt, failed ones included), or `ss -tunap` polled every 0.5 s
  when `strace` is missing or not allowed. It passes (exit 0) when no
  process of the tree connected to, sent to or listened on a non-loopback
  address, fails (exit 1) listing each attempt with its process, protocol,
  addresses and state, and gives no verdict (exit 2) when it cannot observe
  or `vix` exits early. Its limits: `nettop` and `ss` sample, so a
  connection opened and closed between two samples can be missed, and on
  macOS a host name lookup goes through `mDNSResponder`, outside the tree;
  `strace` sees every system call. `scripts/test-network-capture` runs its
  parsers and the loopback rule on canned `nettop`, `strace` and `ss`
  output in the `push` tier of `scripts/check` and in CI's
  `scripts-tests` job; the capture itself times nothing and never runs in
  the gate.

**Shown to fail.** The test-only `network-canary` feature
(`tui/src/network_canary.rs`, in no umbrella or release build) makes
`vix` try to connect to `192.0.2.1:9` (TEST-NET-1, never routed) two
seconds after start-up. With it, `network_sites.rs` counts the canary's
file as unlisted and fails
(`cargo test -p vix-tui --test main --features network-canary network_sites`),
and `scripts/network-capture --canary` reports the attempt and exits 1.

**Result**: measured 2026-12-03 on macOS 27.2.1, Apple M4 Max, 1-minute load 23–31, a debug build of this change: `scripts/network-capture` with the default 600 s saw 8 processes in the tree (`vix` and the `git` processes it started) and no socket of any kind: pass, exit 0. `scripts/network-capture --canary --seconds 30` saw one `SynSent` flow from `vix` to `192.0.2.1:9`: fail, exit 1. On Linux (Debian 12 in the `vix-check-linux` container under Podman, `strace` observer), the same 600 s saw 9 processes and no connect, send or bind beyond loopback: pass, exit 0; `--canary --seconds 30` saw `connect` to `192.0.2.1:9` (`EINPROGRESS`): fail, exit 1. The `ss` fallback has run only on canned output.

## Local IPC: files sent from Vix's terminal (T1048)

The one place Vix listens for another process: a Unix domain socket, made
when the first local terminal opens, so that `vix FILE` typed in that
terminal opens in this Vix. It is not a network listener (no port, no
address), so "No network without the user" above is unchanged.

- **Who can reach it.** The socket is `<pid>.sock` (mode 0600) in a
  directory of mode 0700 that must belong to this user
  (`$XDG_RUNTIME_DIR/vix`, else `<data dir>/run`). Connections are also
  checked by peer credentials (`SO_PEERCRED` on Linux and Android,
  `getpeereid` on macOS and the BSDs); another user's connection is dropped
  unanswered. On other Unixes the file modes are the only check. Windows has
  no socket at all.
- **What it can make Vix do.** Open files and add folders to the workspace,
  through the same paths as **File → Open** and **Add Folder to Workspace**
  (so the size, binary and FIFO guards, and the workspace trust prompts,
  apply), and hold a connection until those tabs close. Nothing is run,
  saved, written or trusted. A process that can reach the socket already runs
  as the user and could start its own Vix on the same files, so this grants
  nothing new; it is a convenience boundary, not a privilege one.
- **Input.** One line of at most 64 KiB, read for at most 2 seconds by the
  socket's own thread, must be version-1 JSON naming 1 to 256 absolute paths
  without NUL; anything else is answered with an error and dropped before it
  reaches the App. The App acts on requests only on its main loop.
- **Who is told the path.** Vix sets `VIX_FORWARD_SOCKET` only in its own
  local terminals (not in tasks, language servers or other children, and not
  in a remote or container shell); with the `terminal_forward` setting off,
  or no socket, it sets it empty there, so a variable inherited from an
  outer Vix's terminal is not passed on. The client side refuses a socket
  owned by another user.
- **Leftovers.** The socket is removed when Vix exits; one left by a crash
  answers nobody, and a `vix` that finds it starts normally.

See `crates/vix-terminal/spec/index.md`, "Opening files in this Vix".

## Which actions start programs (T1059, step 1)

`tui/tests/trust_probe.rs` runs every action id once, in the action sweep's
sandbox, over a workspace nobody has trusted that asks for things to run (a
task in `.vix/run.toml`, an `.envrc`, npm scripts, a `.prettierrc.js`, a
`Makefile`). Besides `git` and a fake `docker`, the sandbox's `PATH` holds a
logging stand-in for 58 programs (shells, build tools, toolchains and language
servers, formatters, environment loaders, network tools, coding agents,
database clients, openers, editors) that records its name and arguments and
runs nothing. It is ignored by default and run by hand:
`cargo test -p vix-tui --test main trust_probe:: -- --ignored`, which writes
`target/trust-probe.tsv`.

The run of 2026-12-20, over 1,070 action ids: `App::new` started none of
them, and 19 actions started one, each through `sh -c`. None is a gap under
the trust model above ("You, at the keyboard ... every action you take
explicitly" and "Your own configuration ... and the commands it names"):

| Actions | What starts | Gate today | Why that is enough |
| ------- | ----------- | ---------- | ------------------ |
| `ai.define`, `ai.explain`, `ai.generate_doc_comment`, `ai.improve`, `ai.summarize` | `ai_command` (the sweep sets the CLI provider) with the selection on standard input | none | Your own setting; a project's `.vix/settings.toml` is read only in a trusted workspace |
| `tools.test` | `test_command` (default `cargo test`), which builds and runs the project's code | none | You chose to run the project's tests, with your own command; the automatic starts that run project code (language servers, environment detectors, project scripts) wait for trust |
| `git.status`, `git.log` and its three `--since` forms, `git.log_graph`, `git.fetch`, `git.pull_ff`, `git.pull_merge`, `git.pull_rebase`, `git.pull_squash`, `git.push` | `git` | none | You chose a Git command. Open risk: Git itself obeys the repository's `.git/config` (`core.fsmonitor`, hooks on pull and merge), which a cloned repository cannot set but a copied or unpacked one can; Vix does not set `safe.directory` or override those for a command you chose |
| `jj.init` | `jj git init --colocate` | none | You chose it; it writes `.jj` and runs no project content |

Not seen by this probe: a start behind a prompt, a key or a chosen list
entry (the tasks of `run.*`, **Run → Start Debugging**, the terminal), which
the trust model already gates or makes explicit, and `git`, which is the
real program rather than a stand-in, so the Git runs Vix makes on its own
(the status at start, the gutter) are not listed; those start no program the
repository names until it is trusted (T1087,
[`vix-git`](../../crates/vix-git/spec/index.md#the-runs-vix-makes-unasked-t1087)). The rest of T1059 (one
trust class per action, checked in one place) builds on this table.

## See also

- [`spec/ci`](../ci/index.md): `cargo deny`, the mutation-testing run.
- [`spec/test`](../test/index.md): fuzzing.
- [`spec/remote-editing`](../remote-editing/index.md): remote workspace trust.
- [`crates/vix-script/spec`](../../crates/vix-script/spec/index.md): the
  workspace trust prompt and the script sandbox.
