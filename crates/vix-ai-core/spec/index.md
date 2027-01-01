# Ai Core

Direct HTTP clients for AI providers (Anthropic, OpenAI-compatible, Ollama)
plus keyring-backed API-key resolution. This is one of *two* ways Vix talks
to an AI assistant — see § Relationship to the CLI path below for how it
fits alongside the original, still-default approach.

## Providers

Three [`Provider`](../src/lib.rs) variants, each a pure request-builder /
response-parser pair (`anthropic`, `openai`, `ollama` modules) plus the
shared transport behind `complete` and `complete_chat` (blocking —
callers run it on a background thread, same as `vix-http-client::send`):

| Provider | Default endpoint | Auth |
| -------- | ----------------- | ---- |
| `anthropic` | `https://api.anthropic.com/v1/messages` | `x-api-key` header |
| `openai` | `https://api.openai.com/v1/chat/completions` | `Authorization: Bearer` |
| `ollama` | `http://localhost:11434/api/generate` | none by default (a self-hosted, authenticated Ollama can still supply a key, sent as `Authorization: Bearer`) |

`openai` is deliberately not limited to `api.openai.com` — the endpoint is
always configurable via `Settings::ai_endpoint`, so this is really "anything
wire-compatible with the OpenAI Chat Completions API": a local gateway, a
self-hosted model server, a proxy in front of another vendor.

Every provider's response parser checks for a JSON `error` field *before*
looking for the expected reply shape and surfaces its message as `Err`.
Only a successful HTTP status can return text. On failure, keep the
provider's error message if available, otherwise report the HTTP status.
A reply is whole only when its stop reason means "finished" or is missing
(some providers omit it): Anthropic `end_turn` or `stop_sequence`, OpenAI
`stop` or `eos`, Ollama `stop`. Anything else is `AiError::Incomplete`, even
with text: a limit, a filter, a refusal, a tool call or a reason this crate
does not know. So is Ollama's `done: false`. Test:
`crates/vix-ai-core/tests/http_smoke.rs::only_a_known_complete_stop_reason_makes_a_reply_whole`.

`complete_with_limit` and `complete_chat_with_limit` set the longest reply, in
tokens: Anthropic `max_tokens`, OpenAI `max_completion_tokens`, Ollama
`options.num_predict`. Zero (and `complete`, `complete_chat`) leaves the
provider's default, except that Anthropic requires a value and gets 16,000,
enough to rewrite a file without a streaming request.

Ollama by default drops what does not fit its context window and reports that
only in its server log, so every Ollama request sends `truncate: false` and
`shift: false` to get an error instead
(`crates/vix-ai-core/tests/http_smoke.rs::ollama_is_asked_to_fail_rather_than_cut_the_prompt`).

A request has 15 seconds to connect and 10 minutes in all.

For chat, `complete_chat` sends user and assistant messages in order,
ending with the current user question. The Ollama generate endpoint takes
the conversation as one prompt. No chat turn becomes a system instruction.
Fixed transforms keep their separate instruction and input.

Tests cover the wire and the App in
`crates/vix-ai-core/tests/http_smoke.rs::limited_replies_never_count_as_complete_edits`,
`crates/vix-ai-core/tests/http_smoke.rs::a_success_shaped_body_cannot_override_http_failure`
and `tui/tests/ai_provider_smoke.rs::chat_sends_the_question_last_with_the_original_roles`.

## Configuration

Five settings (`crates/vix-settings`, documented in
`docs/configuration/index.md`):

- `ai_provider` — `"cli"` (default) or one of `"anthropic"`/`"openai"`/
  `"ollama"`.
- `ai_endpoint` — overrides a provider's default endpoint; empty uses it.
- `ai_model` — overrides a provider's default model id; empty uses it.
- `ai_api_key_command` — a command whose stdout is the API key (see §
  API-key resolution); empty relies on the OS keyring alone.
- `ai_max_tokens` — the longest reply; `0` (the default) leaves the
  provider's.

## API-key resolution

`secret::resolve(provider, api_key_command)` is the same two-step waterfall
`vix-db`'s `secret` module uses for database passwords
(`crates/vix-db/src/secret.rs`), generalized from one saved connection to
one provider name:

1. `api_key_command`'s stdout, if the setting is non-empty (any command that
   prints the key — `pass show anthropic-api-key`, `op read op://…`, a
   wrapper script; run via `sh -c`, so shell syntax works). The command, and
   `secret-tool` in step 2, is stopped after 120 seconds (time to answer a
   passphrase prompt) and at most 64 KiB of its output is read; either is no
   key (T1003, T1004).
2. The OS keyring, account name = the provider's name (`"anthropic"` /
   `"openai"` / `"ollama"`), service `"vix-ai"` — macOS via the native
   Security framework (login Keychain), Windows via Credential Manager, Linux
   via `secret-tool lookup`. On macOS and Windows the lookup is a
   `keyring_core::Entry` built from `keyring-core`'s process-default store;
   this crate never picks a store itself. The App shell installs the platform
   store once at startup (`vix::use_system_keyring`, T790), so a process that
   never does (the test suite) finds no key and never reaches the Keychain.
   Entries keep the same service/account naming keyring 3 used, so keys saved
   before T790 are still found.

Unlike the DB workbench's credential flow, there is no third, interactive
step: an AI request that needs a key and resolves none simply fails
(`Provider::requires_api_key`) with a clear status-line message rather than
pausing to prompt, since a background AI request has no natural place to
block and ask. Store a key once, externally (`secret-tool store`/`security
add-generic-password`, or point `ai_api_key_command` at a password manager),
and every request after that resolves it automatically.

## Relationship to the CLI path

Before this crate existed, Vix's AI features (the AI menu's Summarize/
Explain/Define/Improve/Annotate, the chat panel, and the DB workbench's
natural-language-to-SQL assistant) worked exactly one way: shell out to
whatever CLI the user configures (`Settings::ai_command`, default `claude -p
{prompt}` — also `codex`, `mistral`, `ollama run …`, anything the user has
installed and already authenticated). That path needs no API key inside Vix
at all and remains the default (`ai_provider = "cli"`) — this crate adds a
second, opt-in path for talking to a provider's HTTP API directly, for
users who would rather configure an endpoint/model/key once than depend on
a separate CLI tool being installed. The host (`tui/src/app/ai.rs::spawn_ai_request`)
branches on `ai_provider` and dispatches to whichever path is configured;
every call site above is unaffected either way, since both paths return the
same "reply text or a failure" shape.

## Replies written into a file

`reply` cleans what a model returns. `reply::without_think` drops a
`<think>…</think>` block at the start of any reply. `reply::for_file` also
unwraps a code fence around the whole reply, for text that goes into a file or a
commit message; a think block or a fence is kept when the text being replaced
began with one. Prose before or after a fence is left as it is.

## Fill-in-the-middle prompts (T618)

`fim` builds the request for ghost-text completion (`inline_completion = "ai"`)
and cleans the reply, with no I/O. `fim::INSTRUCTION` tells the model to reply
with only the text to insert; `fim::input` joins the text before the cursor
(its last 2000 characters) and after it (its next 500) around a `<CURSOR>`
marker. The same `complete` call carries it, so every provider works.
`fim::clean` strips a Markdown fence, drops an echo of the already-typed
line prefix, trims leading newlines and trailing blanks, and keeps at most 8
lines and 400 characters; a reply that is empty after that is no suggestion.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). The code-fence parser splits at the first newline instead of slicing, and the prefix window uses a subtraction with a declared fallback.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `FIM-F1` | The text before the cursor is shorter than the prefix window | skip nothing | A short prefix is sent whole. |
