//! Run direct provider requests off the UI thread.
use super::{AiMsg, App};
use vix_ai_core::ChatTurn;

pub(super) enum Request {
    Transform { instruction: String, input: String },
    Chat(Vec<ChatTurn>),
}

impl Request {
    pub(super) fn chat(panel: &crate::ai_panel::Panel, question: &str) -> Self {
        use crate::ai_panel::Role;
        let mut turns: Vec<_> = panel
            .turns
            .iter()
            .filter_map(|turn| match turn.role {
                Role::User => Some(ChatTurn::User(turn.text.clone())),
                Role::Assistant => Some(ChatTurn::Assistant(turn.text.clone())),
                Role::Error => None,
            })
            .collect();
        turns.push(ChatTurn::User(question.to_owned()));
        Self::Chat(turns)
    }
}

impl App {
    /// Resolve the provider settings and run a transform or chat request on
    /// a worker. The same receiver carries CLI and HTTP results.
    pub(super) fn spawn_ai_http(
        &mut self,
        provider: vix_ai_core::Provider,
        request: Request,
    ) -> Option<std::sync::mpsc::Receiver<AiMsg>> {
        let endpoint = if self.settings.ai_endpoint.trim().is_empty() {
            provider.default_endpoint().to_string()
        } else {
            self.settings.ai_endpoint.clone()
        };
        let model = if self.settings.ai_model.trim().is_empty() {
            provider.default_model().to_string()
        } else {
            self.settings.ai_model.clone()
        };
        let key_cmd = self.settings.ai_api_key_command.clone();
        // Fast path when no shell key-command is configured: check the OS
        // keyring immediately so a missing key fails synchronously without
        // starting a worker thread. When `ai_api_key_command` IS configured
        // (e.g. `op read` or `pass`), run it inside the worker thread so a
        // slow external command never freezes the UI thread (audit R4).
        let pre_resolved_key = if key_cmd.trim().is_empty() {
            let key = vix_ai_core::secret::resolve(provider.name(), "").unwrap_or_default();
            if provider.requires_api_key() && key.is_empty() {
                self.messages
                    .error(t!("msg.ai_no_api_key", provider = provider.name()).to_string());
                return None;
            }
            Some(key)
        } else {
            None
        };
        let no_key_msg = t!("msg.ai_no_api_key", provider = provider.name()).to_string();
        let incomplete_msg = t!("msg.ai_incomplete").to_string();

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let api_key = match pre_resolved_key {
                Some(k) => k,
                None => vix_ai_core::secret::resolve(provider.name(), &key_cmd).unwrap_or_default(),
            };
            if provider.requires_api_key() && api_key.is_empty() {
                let _ = tx.send(AiMsg::Failed(Some(no_key_msg)));
                return;
            }
            let result = match request {
                Request::Transform { instruction, input } => vix_ai_core::complete(
                    provider,
                    &endpoint,
                    &model,
                    &api_key,
                    &instruction,
                    &input,
                ),
                Request::Chat(turns) => {
                    vix_ai_core::complete_chat(provider, &endpoint, &model, &api_key, &turns)
                }
            };
            let _ = tx.send(match result {
                Ok(text) => AiMsg::Done(text),
                Err(vix_ai_core::AiError::Incomplete) => AiMsg::Failed(Some(incomplete_msg)),
                Err(reason) => AiMsg::Failed(Some(reason.to_string())),
            });
        });
        Some(rx)
    }
}
