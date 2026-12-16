# Lessons from Andesine

**Status:** research and advice (2026-12-16). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T1053–T1055 in
[`tasks.md`](../../../tasks.md#run-and--lessons-from-andesine-2026-12-16)
and the strategic summary is in
[`plan.md`](../../../plan.md#lessons-from-andesine-assessed-2026-12-16).

*Sources: a read-only clone of
[vriteio/andesine](https://github.com/vriteio/andesine) at commit `5e1fe72`
(2026-12-15), read as data (nothing from it was built or run), and the
GitHub API (read-only) for figures. Every file link below is pinned to that
commit. Vix facts are from this repository at `84d87f55`. Andesine's core
is AGPL-3.0 (public packages MIT, billing code Elastic License 2.0): Vix
takes ideas from it, never code.*

## What it is

Andesine (formerly Vrite) is a "versatile content workspace": a knowledge
base, headless CMS and documentation platform in one web app, self-hosted or
in its cloud ([README](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/README.md)). It is not an editor of files, so
its lessons for Vix are about **agents and review**, not editing.

| Fact | Evidence |
| --- | --- |
| TypeScript and SolidJS monorepo; created 2023-05-15; 494 commits, almost all from one author; about 2,100 stars | git log, GitHub API |
| AGPL-3.0 by default; public packages MIT; billing code Elastic License 2.0 | [LICENSE](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/LICENSE) |
| An MCP server for Claude, ChatGPT, Cursor and others. **Agents suggest edits for people to approve** (`suggest_edit`, `add_comment` with a suggestion, `apply_suggestion`) and see only what the key allows | [server.ts](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/packages/private/mcp/src/server.ts), [comments.ts](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/packages/private/mcp/src/tools/comments.ts) |
| **Tools are listed only when the key holds their permission**, a read-only switch drops every write tool, and the server's instructions tell the agent how to recover: "read the error and its hints, read the entry again, and retry" | [server.ts](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/packages/private/mcp/src/server.ts) |
| **Reads return a content hash**; edits are block operations against it, so an agent cannot overwrite text it has not seen | [SKILL.md](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/plugins/andesine/skills/andesine/SKILL.md) |
| **Comments anchored to quoted text** carry a status: active (the quote still matches; a suggestion moves onto later edits), outdated (the quoted text changed) or orphaned (the text is gone) | [comments.ts](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/packages/private/mcp/src/tools/comments.ts) |
| **One-command install into agent clients**: a Claude Code plugin marketplace (its marketplace manifest, a plugin with `.mcp.json` and a skill), a Cursor plugin, a Gemini CLI extension, and an MCPB bundle for Claude Desktop with typed user settings (a secret key, a read-only switch) | [marketplace.json](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/.claude-plugin/marketplace.json), [plugin](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/plugins/andesine), [gemini-extension.json](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/gemini-extension.json), [MCPB manifest](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/packages/private/mcpb/manifest.json) |
| Extensions run in a sandbox, and administrators grant each permission | [README](https://github.com/vriteio/andesine/blob/5e1fe72f629013a8f9910f6e8e61e3e90396a70e/README.md#-features) |

## What it does well

1. **Agents propose, people decide.** Writing is a suggestion by default,
   with a review step the person already knows.
2. **Agents cannot clobber what they have not read**: every edit names the
   version it was made against.
3. **Installing it into an agent is one command** in each popular client.

## What Vix should adopt

| # | Lesson | Vix today | Value | Effort | Task |
| --- | --- | --- | --- | --- | --- |
| 1 | An MCP client can propose edits that the person reviews in Vix, made against a content hash | `vix --mcp` is read-only (ten tools, all `readOnlyHint`); agents that write go through ACP's hunk review | High: Claude Code, Cursor and others already speak MCP | Medium | T1053 |
| 2 | One-command install of Vix's MCP server in Claude Code, Cursor, Gemini CLI and Claude Desktop | Users configure `vix --mcp` by hand from `spec/mcp-server` | Medium | Small | T1054 (done) |
| 3 | Review comments anchored to quoted text, shown as outdated or orphaned when the code changes | Review comments are kept across a re-diff by their place in the diff | Medium | Medium | T1055 |

### Already in Vix

- The MCP server sends `instructions` in its `initialize` reply
  (`spec/mcp-server`).
- Agents' file writes are reviewed hunk by hunk before they touch a buffer
  (`vix-acp`); every multi-file change can be reverted, after a restart too
  (T1046).
- Plugins are Rhai scripts with a trust record per plugin (`vix-script`).
- Cowork guests have view, edit and edit+terminal levels, read-only by
  default (`spec/cowork`).

## What Vix should not copy

- **A web CMS, hosted docs sites and a content API.** Out of scope for an
  editor.
- **Two-way sync with a Git host's Markdown.** Vix works on the files
  themselves.
- **Cloud AI answers over the workspace.** Vix's assistant is the user's own
  provider; nothing is indexed in a cloud.
- **Elastic-licensed parts or any AGPL code.**

## Risks

- **A write path from an MCP client** is new attack surface. T1053 is off by
  default, never writes a file itself (suggestions wait for the person in
  Vix), honors project trust and read-only paths, and caps sizes.
- **Plugin manifests become a promise.** T1054 checks them in the gate, and
  listing them in any public marketplace is a separate, maintainer-approved
  step.

## An honest comparison

Andesine and Vix overlap only where people and agents edit the same text.
There Andesine is ahead in one habit worth copying: an agent's change is a
suggestion against a known version, reviewed where people already review.
Vix already does this for agents it runs; T1053 extends it to every MCP
client.
