# Lessons from Wu

**Status:** research and advice (2026-12-23). Nothing here is implemented
unless its row says done. The adopted lessons are T1082–T1084 in
[`tasks.md`](../../../../tasks.md#run-wu--lessons-from-wu-2026-12-23); the
summary is in [`plan.md`](../../../../plan.md#lessons-from-wu-assessed-2026-12-23).

*Sources: a shallow clone of [dstrml/wu](https://github.com/dstrml/wu) at
`a89e919` (2026-12-22, version 1.8.1), read as data; nothing from it was built
or run. Repository facts are from the GitHub API on 2026-12-23. Vix facts are
from this repository at `98f5500e`. Wu is GPL-3.0-or-later with some Apache-2.0
parts: this page takes ideas only, no code.*

## What it is

Wu is a fork of Zed that removes accounts and telemetry and adds a chat panel
which drives the coding agents a user already has: Claude Code, Codex,
OpenCode and Antigravity ([README](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/README.md)). Most of its code is Zed's, so
this study looks at what Wu changed.

| Fact | Evidence |
| --- | --- |
| Created 2026-08-28; 943 stars, 89 forks, 16 open issues of 48 filed; one author made nearly every commit of its own | GitHub API |
| About 1.15 million lines of Rust, mostly inherited; the agent crates are about 62,000 | counted from the clone |
| A public memory comparison with Zed and VS Code: method, sample counts, limits and the runner | [memory-benchmark.md](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/docs/memory-benchmark.md) |
| The change gutter runs Git's checkout filters, only in a trusted worktree | [repository.rs](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/crates/git/src/repository.rs) (`load_diff_revisions`) |
| Asks before quitting while an agent works; stops an agent left idle for 15 minutes | [CHANGELOG](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/.github/release/CHANGELOG.md) (1.1.5, 1.5.0) |
| "Copy with file location": the selection as a fenced block under `path:line` | [editor.rs](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/crates/editor/src/editor.rs) (`copy_with_file_location`) |
| A release build fails when a string or command lacks its Chinese text | [release.yml](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/.github/workflows/release.yml) |

## What it does well

1. **Small fixes for real repositories.** A user of git-crypt saw nonsense
   gutter marks. The fix asks Git for the file as a checkout would write it,
   refuses to do that in an untrusted folder because filters run commands, and
   has a test with a real filter.
2. **It treats a working agent as unsaved work.** Quitting asks first, and a
   dot shows which project has an agent working or waiting.
3. **It uses the agents people already pay for**, through their own command-line
   tools, with no key to paste.
4. **A benchmark with its limits written down**: software rendering, one Linux
   machine, no language servers.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| - | ------ | --------- | ----- | ------ | ---- |
| 1 | Compare with, and stage from, the text Git would check out | **A bug, reproduced below**: wrong gutter marks and a damaged index for files with a Git filter | High: staging one hunk can put corrupt content in a commit | M | T1082 |
| 2 | Ask before quitting while an agent is working | `App::request_quit` asks about unsaved tabs only; a running agent turn is interrupted without a question | Medium: a long turn can be lost to one key | S | T1083 |
| 3 | Copy the selection with its path and line | No action copies a path or a location (searched the action catalog and menus) | Medium: the usual way to quote code to a colleague or an agent | S | T1084 |

**The filter bug.** `vix_git::head_blob`, `index_blob` and `rev_blob` read the
stored blob with `git show`. For a file under git-crypt, Git LFS or any
`filter=` attribute, the stored blob is not the text in the editor. A scratch
program called the same `vix-git` functions the App calls, on a file whose
filter is ROT13:

| Step | Result |
| --- | --- |
| `git status` on the untouched file | clean |
| `diff_marks` on the untouched file | every line marked modified |
| Change line 1 and stage it as `App::stage_hunk` does (`index_blob`, then `stage_content`) | reports success |
| The index, as Git would check it out | line 1 right, **every other line scrambled** |

`stage_content` runs the filter over text that was already filtered. The
App's "index diverged" check does not catch it, because both sides of that
check are the stored form. The App itself was not driven; its code follows
the same steps. Wu's fix covers only blobs that look binary, so an LFS pointer,
which is plain text, would still be wrong there. Vix should cover both.

Already in Vix, so nothing to do: attaching to a running container, the Git
panel noticing outside changes, several agents, sessions that resume, no
account and no telemetry (T891 checks it).

Ideas to keep in a pocket: stopping an ACP agent that has been idle for a long
time (Vix's own agents start one process per turn, so only ACP would gain);
a dot on a workspace whose agent is waiting.

## What Vix should not copy

1. **Forking a large editor.** Wu merges several Zed releases at a time, over a
   million lines it did not write.
2. **Moving TLS from aws-lc to `ring`** (1.6.0). Vix keeps aws-lc for
   post-quantum key exchange (T954, T956).
3. **Updating other people's agent tools by itself.** Vix starts what the user
   installed.
4. **Banning AI co-author lines.** Wu's
   [contributing guide](https://github.com/dstrml/wu/blob/a89e919f816a77a75e0d4da4fd2f6a292691bd95/CONTRIBUTING.md) does; Vix's `AI_STATEMENT.md` chose to
   disclose instead. Its other rule, that authors must read and understand
   their whole diff, is a good one.
5. **Any Wu code.** The GPL does not fit Vix's licence.

## Risks in this reading

I read the changelog, the contributor rules, the benchmark and the commits
named above, not the agent crates in full. Wu's memory figures are its own. A
competitor's run gives Wu 171 MiB settled footprint against Zed's 173, on a
busy Mac ([RSCode benchmark](https://github.com/rokartur/rscode/blob/048931a507e9d1facee2cfb82f91d73130dd483f/port/results/project/benchmark.md)), so the lead
over Zed depends on the workload.

## An honest comparison

| Area | Wu | Vix |
| ---- | -- | --- |
| Surface | A GPU desktop app | A terminal app, and seven experimental or candidate GUIs |
| Agents | A polished chat over four agent tools: queue, forks, search, images | ACP, native Codex and Claude, handoffs, worktrees; plainer |
| Code of its own | Agent panel, themes, fixes over Zed | All of it |
| Files with Git filters | Right for binary blobs in trusted folders | Wrong today (T1082) |
| Languages | English and Chinese | 15 locales |
