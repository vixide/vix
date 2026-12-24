//! Requests a newer one replaces (T1100): asking again for the same thing about
//! the same document cancels the earlier request, so a server does not spend
//! time on an answer nobody will read. See `spec/index.md` § Replaced requests.

use std::path::Path;

use serde_json::{Value, json};
use vix_lsp_core::message;

use crate::{Pending, Server, Target};

/// LSP `RequestCancelled`: the client cancelled the request.
const REQUEST_CANCELLED: i64 = -32800;
/// LSP `ContentModified`: the document changed while the server computed.
const CONTENT_MODIFIED: i64 = -32801;
/// LSP `ServerCancelled`: the server gave the request up itself.
pub(crate) const SERVER_CANCELLED: i64 = -32802;

/// The JSON-RPC error code of `msg`, if it is an error reply with one.
pub(crate) fn error_code(msg: &Value) -> Option<i64> {
    msg.get("error")?.get("code")?.as_i64()
}

impl Pending {
    /// What a request of this kind replaces: an unanswered one for the same
    /// document with the same value here. `None` for a request that is never
    /// cancelled: an edit or a list the user asked for, or one of several that
    /// are all wanted (one resolve per lens).
    fn replaces(self) -> Option<Pending> {
        match self {
            Pending::Hover
            | Pending::Completion
            | Pending::SignatureHelp
            | Pending::DocumentHighlight
            | Pending::InlayHint
            | Pending::CodeLensAuto
            | Pending::InlineCompletion
            | Pending::DocumentColor
            | Pending::DocumentLink
            | Pending::DocumentDiagnostics => Some(self),
            Pending::SemanticTokens
            | Pending::SemanticTokensDelta
            | Pending::SemanticTokensRange => Some(Pending::SemanticTokens),
            _ => None,
        }
    }

    /// Whether error reply `msg` only says that this request was overtaken: by
    /// a newer one, or by an edit. There is nothing to tell the user, and what
    /// the last good answer put on screen stays.
    pub(crate) fn overtaken(self, msg: &Value) -> bool {
        self.replaces().is_some()
            && matches!(
                error_code(msg),
                Some(REQUEST_CANCELLED | CONTENT_MODIFIED | SERVER_CANCELLED)
            )
    }
}

impl Server {
    /// Send request `method` of `kind` about the open document `uri`, first
    /// cancelling the unanswered one it replaces. With `path`, the document and
    /// its version are kept, so the reply is routed to it and dropped when it
    /// has moved on (T652).
    pub(crate) fn ask(
        &mut self,
        kind: Pending,
        method: &str,
        uri: &str,
        path: Option<&Path>,
        params: &Value,
    ) {
        let id = self.alloc_id();
        if let Some(what) = kind.replaces()
            && let Some(old) = self.latest.insert((what, uri.to_string()), id)
            && self.pending.remove(&old).is_some()
        {
            self.targets.remove(&old);
            self.cancel(old);
        }
        self.pending.insert(id, kind);
        if let Some(path) = path
            && let Some(&version) = self.docs.get(uri)
        {
            self.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.to_string(),
                    version,
                },
            );
        }
        self.send(message::request(id, method, params));
    }

    /// Tell the server request `id` is no longer wanted; one still queued for
    /// a starting server is just not sent.
    fn cancel(&mut self, id: i64) {
        if self.ready {
            self.write_now(&message::notification(
                "$/cancelRequest",
                &json!({ "id": id }),
            ));
        } else {
            self.queue
                .retain(|m| m.get("id").and_then(Value::as_i64) != Some(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::LspEvent;
    use crate::rig_tests::{Rig, file};

    /// The ids the client cancelled, and the ids of its requests.
    fn cancelled_and_sent(rig: &mut Rig) -> (Vec<i64>, Vec<i64>) {
        let sent = rig.sent();
        let cancelled = sent
            .iter()
            .filter(|m| m["method"] == "$/cancelRequest")
            .filter_map(|m| m["params"]["id"].as_i64())
            .collect();
        let asked = sent.iter().filter_map(|m| m["id"].as_i64()).collect();
        (cancelled, asked)
    }

    fn overtaken(rig: &mut Rig, id: i64, code: i64) -> Vec<LspEvent> {
        rig.deliver(json!({
            "jsonrpc": "2.0", "id": id,
            "error": {"code": code, "message": "content modified"}
        }))
    }

    #[test]
    fn a_newer_request_of_the_same_kind_cancels_the_unanswered_one() {
        let asks: [fn(&mut Rig); 5] = [
            |r| r.lsp.request_hover(&file(), 0, 1),
            |r| r.lsp.request_completion(&file(), 0, 1),
            |r| r.lsp.request_signature_help(&file(), 0, 1),
            |r| r.lsp.request_document_highlight(&file(), 0, 1),
            |r| r.lsp.request_inlay_hint(&file(), (0, 0), (0, 5)),
        ];
        for (n, ask) in asks.iter().enumerate() {
            let mut rig = Rig::open();
            ask(&mut rig);
            let (cancelled, first) = cancelled_and_sent(&mut rig);
            assert_eq!(cancelled, Vec::<i64>::new(), "ask {n}");
            ask(&mut rig);
            let (cancelled, second) = cancelled_and_sent(&mut rig);
            assert_eq!(cancelled, first, "ask {n}");
            assert_eq!(rig.server().pending.len(), 1, "ask {n}");
            // The server's answer to the cancelled one is not an error.
            assert!(overtaken(&mut rig, first[0], -32800).is_empty(), "ask {n}");
            // Once answered, there is nothing left to cancel.
            rig.answer(second[0], Value::Null);
            ask(&mut rig);
            assert_eq!(cancelled_and_sent(&mut rig).0, Vec::<i64>::new(), "ask {n}");
        }
    }

    #[test]
    fn another_kind_or_document_is_not_cancelled() {
        let mut rig = Rig::open();
        let other = std::path::PathBuf::from("/proj/b.rs");
        rig.lsp.did_open(&other, "b");
        rig.lsp.request_hover(&file(), 0, 1);
        rig.lsp.request_hover(&other, 0, 1);
        rig.lsp.request_completion(&file(), 0, 1);
        assert_eq!(cancelled_and_sent(&mut rig).0, Vec::<i64>::new());
        assert_eq!(rig.server().pending.len(), 3);
    }

    #[test]
    fn an_edit_the_user_asked_for_is_never_cancelled_and_its_error_is_shown() {
        let mut rig = Rig::open();
        for _ in 0..2 {
            rig.lsp.request_rename(&file(), 0, 3, "name");
            rig.lsp.request_formatting(&file(), 4);
            rig.lsp
                .request_code_action(&file(), (0, 0), (0, 1), &json!([]));
        }
        let (cancelled, asked) = cancelled_and_sent(&mut rig);
        assert_eq!(cancelled, Vec::<i64>::new());
        assert_eq!(asked.len(), 6);
        assert!(matches!(
            overtaken(&mut rig, asked[0], -32801)[..],
            [LspEvent::RequestFailed(_)]
        ));
    }

    #[test]
    fn a_request_overtaken_by_an_edit_shows_no_error_but_a_real_one_does() {
        let mut rig = Rig::open();
        for code in [-32800, -32801, -32802] {
            rig.lsp.request_signature_help(&file(), 0, 1);
            let (_, asked) = cancelled_and_sent(&mut rig);
            assert!(overtaken(&mut rig, asked[0], code).is_empty(), "{code}");
        }
        rig.lsp.request_signature_help(&file(), 0, 1);
        let (_, asked) = cancelled_and_sent(&mut rig);
        assert!(matches!(
            rig.fail(asked[0], Some("broken"))[..],
            [LspEvent::RequestFailed(_)]
        ));
    }

    #[test]
    fn a_replaced_request_still_queued_for_a_starting_server_is_never_sent() {
        let mut rig = Rig::new(false);
        rig.lsp.did_open(&file(), "fn main() {}\n");
        rig.lsp.request_hover(&file(), 0, 1);
        rig.lsp.request_hover(&file(), 0, 2);
        rig.initialize(json!({"capabilities": {}}));
        assert_eq!(
            rig.methods(),
            ["initialized", "textDocument/didOpen", "textDocument/hover"]
        );
    }
}
