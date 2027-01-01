//! Direct HTTP clients for AI providers, as an alternative to the CLI
//! shell-out `vix`'s AI features have always used (see [`Settings::ai_command`]
//! in `vix-settings` — `ai_provider = "cli"` is still the default, unchanged).
//!
//! Selecting a provider here (`"anthropic"`, `"openai"`, or `"ollama"`)
//! makes the AI menu, chat panel, and DB assistant call that provider's
//! HTTP API directly instead of shelling out — no CLI tool required, at the
//! cost of Vix now needing to hold an API key itself (Anthropic and
//! `OpenAI`-compatible only; Ollama's local server needs none by default). See
//! [`secret`] for how that key is resolved.
//!
//! Each provider module ([`anthropic`], [`openai`], [`ollama`]) is a pure
//! request-builder/response-parser pair, unit-tested with fixture JSON and
//! no network I/O — [`complete`] is the one function that actually performs
//! the HTTP call (`ureq`, blocking), matching the split `vix-lsp-core`/
//! `vix-lsp` and `vix-db`'s `ai`/`app.rs` already use elsewhere in this
//! workspace.
//!
//! The [`fim`] module is separate from the provider modules: it builds the
//! prompt for ghost-text (fill-in-the-middle) completion and cleans the reply,
//! and rides on the same [`complete`] call. Errors from every provider are the
//! one [`AiError`] type. The owning spec is `crates/vix-ai-core/spec/index.md`.
//!
//! [`Settings::ai_command`]: https://docs.rs/vix-settings (see `crates/vix-settings/src/lib.rs`)

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

pub mod anthropic;
pub mod fim;
pub mod ollama;
pub mod openai;
pub mod reply;
pub mod secret;

/// An HTTP AI backend `vix-ai-core` can talk to directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// Anthropic's Messages API (`https://api.anthropic.com/v1/messages`).
    Anthropic,
    /// The `OpenAI` Chat Completions API, or anything wire-compatible with it
    /// (a local gateway, a self-hosted model server, …) — the endpoint is
    /// always configurable, so this is not limited to `api.openai.com`.
    OpenAi,
    /// A local (or remote) Ollama server's `/api/generate` endpoint.
    Ollama,
}

impl Provider {
    /// Parse a [`Settings::ai_provider`] value (`"anthropic"`, `"openai"`,
    /// `"ollama"`); `None` for `"cli"` (the default, handled entirely by the
    /// host's own CLI shell-out, never routed through this crate) or an
    /// unrecognized string.
    ///
    /// [`Settings::ai_provider`]: https://docs.rs/vix-settings
    #[must_use]
    pub fn parse(name: &str) -> Option<Provider> {
        match name {
            "anthropic" => Some(Provider::Anthropic),
            "openai" => Some(Provider::OpenAi),
            "ollama" => Some(Provider::Ollama),
            _ => None,
        }
    }

    /// The canonical lowercase name — the same string [`Provider::parse`]
    /// accepts, and the keyring account name [`secret::resolve`] looks up.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::Ollama => "ollama",
        }
    }

    /// The endpoint used when [`Settings::ai_endpoint`] is empty.
    ///
    /// [`Settings::ai_endpoint`]: https://docs.rs/vix-settings
    #[must_use]
    pub fn default_endpoint(self) -> &'static str {
        match self {
            Provider::Anthropic => "https://api.anthropic.com/v1/messages",
            Provider::OpenAi => "https://api.openai.com/v1/chat/completions",
            Provider::Ollama => "http://localhost:11434/api/generate",
        }
    }

    /// The model id used when [`Settings::ai_model`] is empty. A reasonable
    /// starting point, not a recommendation to stay on it forever — set
    /// `ai_model` explicitly once you know what you want.
    ///
    /// [`Settings::ai_model`]: https://docs.rs/vix-settings
    #[must_use]
    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Anthropic => "claude-sonnet-5",
            Provider::OpenAi => "gpt-4o-mini",
            Provider::Ollama => "llama3.2",
        }
    }

    /// Whether this provider needs an API key at all — Ollama's default
    /// (a local server) does not, though [`secret::resolve`] is still
    /// consulted for a self-hosted Ollama behind auth.
    #[must_use]
    pub fn requires_api_key(self) -> bool {
        matches!(self, Provider::Anthropic | Provider::OpenAi)
    }

    // The three private helpers below only dispatch to the matching provider
    // module, keeping `complete` provider-agnostic.
    fn request_body(self, model: &str, instruction: &str, input: &str) -> serde_json::Value {
        match self {
            Provider::Anthropic => anthropic::request_body(model, instruction, input),
            Provider::OpenAi => openai::request_body(model, instruction, input),
            Provider::Ollama => ollama::request_body(model, instruction, input),
        }
    }

    fn headers(self, api_key: &str) -> Vec<(&'static str, String)> {
        match self {
            Provider::Anthropic => anthropic::headers(api_key),
            Provider::OpenAi => openai::headers(api_key),
            Provider::Ollama => ollama::headers(api_key),
        }
    }

    fn parse_response(self, body: &serde_json::Value) -> Result<String, AiError> {
        match self {
            Provider::Anthropic => anthropic::parse_response(body),
            Provider::OpenAi => openai::parse_response(body),
            Provider::Ollama => ollama::parse_response(body),
        }
    }
}

/// Why an AI request failed (T673).
///
/// [`Display`](std::fmt::Display) yields the bare message (no prefix), ready to
/// show in a status line. `#[non_exhaustive]`: match with a wildcard arm.
#[derive(Debug)]
#[non_exhaustive]
pub enum AiError {
    /// The request never got a reply: DNS, connection or TLS failure.
    Transport(String),
    /// A non-success HTTP response without a provider error message.
    Http(u16),
    /// The provider indicated that generation stopped before completion.
    Incomplete,
    /// The provider replied with something that isn't JSON.
    NotJson(String),
    /// The provider reported an error; this is its own message (a bad API
    /// key, an unknown model, a rate limit).
    Api(String),
    /// The reply had no usable text; says what was missing.
    NoContent(&'static str),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(why) | Self::NotJson(why) | Self::Api(why) => f.write_str(why),
            Self::NoContent(what) => f.write_str(what),
            Self::Http(status) => write!(f, "HTTP {status}"),
            Self::Incomplete => f.write_str("incomplete generation"),
        }
    }
}

impl std::error::Error for AiError {}

/// Send `instruction` (the fixed system-level directions — what the CLI path
/// puts in `{prompt}`) and `input` (the schema/selection/question — what the
/// CLI path feeds on stdin) to `provider` at `endpoint` using `model`,
/// blocking until a reply or a clear error message.
///
/// Call from a background thread — like `vix-http-client::send`, this blocks
/// on network I/O and must never run on the render/event-loop thread. An
/// HTTP error status is not treated as a transport failure: the response
/// body is still parsed, since every provider here returns a JSON `error`
/// object worth surfacing rather than a bare status code.
///
/// # Errors
///
/// [`AiError::Transport`] on a transport failure (DNS, connection, TLS),
/// [`AiError::NotJson`] for a non-JSON body, [`AiError::Api`] when the
/// provider reports an error, and [`AiError::NoContent`] for a reply with no
/// usable text. A failed status without provider details returns
/// [`AiError::Http`]. Explicitly truncated output returns [`AiError::Incomplete`].
pub fn complete(
    provider: Provider,
    endpoint: &str,
    model: &str,
    api_key: &str,
    instruction: &str,
    input: &str,
) -> Result<String, AiError> {
    complete_with_limit(provider, endpoint, model, api_key, instruction, input, 0)
}

/// [`complete`], asking for at most `max_tokens` of reply. Zero leaves the
/// provider's own default (Anthropic needs a limit, so it gets one that fits a
/// whole file).
///
/// # Errors
///
/// As [`complete`].
pub fn complete_with_limit(
    provider: Provider,
    endpoint: &str,
    model: &str,
    api_key: &str,
    instruction: &str,
    input: &str,
    max_tokens: u32,
) -> Result<String, AiError> {
    let mut body = provider.request_body(model, instruction, input);
    limit_reply(provider, &mut body, max_tokens);
    send(provider, endpoint, api_key, &body)
}

/// Put the reply limit, when there is one, where `provider` reads it.
fn limit_reply(provider: Provider, body: &mut serde_json::Value, max_tokens: u32) {
    use serde_json::json;
    if max_tokens == 0 {
        return;
    }
    let (key, value) = match provider {
        Provider::Anthropic => ("max_tokens", json!(max_tokens)),
        Provider::OpenAi => ("max_completion_tokens", json!(max_tokens)),
        Provider::Ollama => ("options", json!({ "num_predict": max_tokens })),
    };
    if let Some(body) = body.as_object_mut() {
        body.insert(key.to_string(), value);
    }
}

/// Only a stop reason known to mean "finished", or none at all, makes a reply
/// whole: after a filter, a refusal, a limit or anything unknown, the text is
/// not the answer, and an edit command would write it over the file.
pub(crate) fn whole_reply(
    reason: Option<&serde_json::Value>,
    finished: &[&str],
) -> Result<(), AiError> {
    match reason {
        None | Some(serde_json::Value::Null) => Ok(()),
        Some(reason) if reason.as_str().is_some_and(|r| finished.contains(&r)) => Ok(()),
        Some(_) => Err(AiError::Incomplete),
    }
}

/// A visible conversation message. Local error notices stay in the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatTurn {
    /// Text supplied by the user.
    User(String),
    /// A previous assistant response.
    Assistant(String),
}

/// Send an ordered conversation including the current user question.
/// The configured Ollama generate endpoint takes a single text prompt.
///
/// # Errors
/// Returns the same provider and transport errors as [`complete`].
pub fn complete_chat(
    provider: Provider,
    endpoint: &str,
    model: &str,
    api_key: &str,
    turns: &[ChatTurn],
) -> Result<String, AiError> {
    complete_chat_with_limit(provider, endpoint, model, api_key, turns, 0)
}

/// [`complete_chat`] with a reply limit, as in [`complete_with_limit`].
///
/// # Errors
///
/// As [`complete`].
pub fn complete_chat_with_limit(
    provider: Provider,
    endpoint: &str,
    model: &str,
    api_key: &str,
    turns: &[ChatTurn],
    max_tokens: u32,
) -> Result<String, AiError> {
    let mut body = chat_body(provider, model, turns);
    limit_reply(provider, &mut body, max_tokens);
    send(provider, endpoint, api_key, &body)
}

fn chat_body(provider: Provider, model: &str, turns: &[ChatTurn]) -> serde_json::Value {
    use serde_json::json;
    if provider == Provider::Ollama {
        let mut prompt = String::new();
        for turn in turns {
            if !prompt.is_empty() {
                prompt.push_str("\n\n");
            }
            let text = match turn {
                ChatTurn::User(text) => {
                    prompt.push_str("User: ");
                    text
                }
                ChatTurn::Assistant(text) => {
                    prompt.push_str("Assistant: ");
                    text
                }
            };
            prompt.push_str(text);
        }
        return json!({"model": model, "prompt": prompt, "stream": false,
            "truncate": false, "shift": false});
    }
    let messages: Vec<_> = turns
        .iter()
        .map(|turn| match turn {
            ChatTurn::User(text) => json!({"role":"user", "content":text}),
            ChatTurn::Assistant(text) => json!({"role":"assistant", "content":text}),
        })
        .collect();
    if provider == Provider::Anthropic {
        json!({"model":model, "messages":messages, "max_tokens":anthropic::MAX_TOKENS})
    } else {
        json!({"model":model, "messages":messages})
    }
}

fn send(
    provider: Provider,
    endpoint: &str,
    api_key: &str,
    body: &serde_json::Value,
) -> Result<String, AiError> {
    // Enforce explicit connect/global timeouts so a hung endpoint cannot leak
    // background threads, and disable automatic redirects so provider API key
    // headers (`x-api-key`, `Authorization`) can never leak across origins.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        // A reply that rewrites a whole file takes minutes to arrive. The
        // caller can stop waiting before this (Vix: `ai.cancel`).
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .max_redirects(0)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                // `aws-lc-rs`, which offers the hybrid `X25519MLKEM768` first
                // (spec/post-quantum-cryptography/vix.md).
                .unversioned_rustls_crypto_provider(std::sync::Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        )
        .build()
        .into();
    // Serialized here (compact) rather than via `send_json`, which pretty-prints.
    let mut req = agent
        .post(endpoint)
        .header("content-type", "application/json");
    for (name, value) in provider.headers(api_key) {
        req = req.header(name, &value);
    }
    let mut response = req
        .send(body.to_string())
        .map_err(|e| AiError::Transport(e.to_string()))?;
    let status = response.status();
    let result = response
        .body_mut()
        .read_json::<serde_json::Value>()
        .map_err(|e| AiError::NotJson(e.to_string()))
        .and_then(|json| provider.parse_response(&json));
    if status.is_success() || matches!(result, Err(AiError::Api(_))) {
        result
    } else {
        Err(AiError::Http(status.as_u16()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_keeps_the_current_question_out_of_system_instructions() {
        use serde_json::json;
        let turns = [
            ChatTurn::User("one".into()),
            ChatTurn::Assistant("two".into()),
            ChatTurn::User("three".into()),
        ];
        for p in [Provider::OpenAi, Provider::Anthropic] {
            let body = chat_body(p, "model", &turns);
            assert_eq!(
                body["messages"],
                json!([{"role":"user","content":"one"},{"role":"assistant","content":"two"},{"role":"user","content":"three"}])
            );
            assert!(body.get("system").is_none());
            if p == Provider::Anthropic {
                assert_eq!(body["max_tokens"], anthropic::MAX_TOKENS);
            }
        }
        let body = chat_body(Provider::Ollama, "model", &turns);
        assert_eq!(body["prompt"], "User: one\n\nAssistant: two\n\nUser: three");
        assert_eq!(body["stream"], false);
        assert!(body.get("system").is_none());
    }

    #[test]
    fn parse_round_trips_through_name() {
        for p in [Provider::Anthropic, Provider::OpenAi, Provider::Ollama] {
            assert_eq!(Provider::parse(p.name()), Some(p));
        }
    }

    #[test]
    fn cli_and_unknown_names_are_not_a_provider() {
        assert_eq!(Provider::parse("cli"), None);
        assert_eq!(Provider::parse(""), None);
        assert_eq!(Provider::parse("gpt5"), None);
    }

    #[test]
    fn only_the_key_bearing_providers_require_a_key() {
        assert!(Provider::Anthropic.requires_api_key());
        assert!(Provider::OpenAi.requires_api_key());
        assert!(!Provider::Ollama.requires_api_key());
        assert!(
            Provider::Anthropic
                .default_endpoint()
                .contains("anthropic.com")
        );
        assert!(Provider::Ollama.default_endpoint().contains("11434"));
        assert!(Provider::Anthropic.default_model().contains("claude"));
        let req = Provider::Anthropic.request_body("claude-sonnet-5", "hi", "code");
        assert_eq!(req["model"], "claude-sonnet-5");
        let hdrs = Provider::Anthropic.headers("sk-test");
        assert!(hdrs.iter().any(|(k, _)| *k == "x-api-key"));
        let parsed = Provider::Anthropic
            .parse_response(&serde_json::json!({"content": [{"type": "text", "text": "ok"}]}))
            .unwrap();
        assert_eq!(parsed, "ok");
        assert_eq!(AiError::NoContent("empty").to_string(), "empty");
    }
}
