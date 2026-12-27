//! URIs from a server that name another computer (T1127).
//!
//! Turned into a path on Windows, `file://host/share/a` is a UNC path, and
//! merely looking at it signs in to `host` with the user's credentials. So a
//! message naming a computer that no workspace folder or open document is on
//! is not acted on: a notification is dropped, a request gets a refusal and a
//! response counts as empty. [`LspEvent::RefusedHost`] names the computer.

use serde_json::{Value, json};
use vix_lsp_core::uri::remote_host;

use crate::{INITIALIZE_ID, Lsp, LspEvent, path_to_uri};

/// The keys under which protocol messages carry a document's URI.
const URI_KEYS: [&str; 4] = ["uri", "targetUri", "oldUri", "newUri"];

/// The first computer a URI in `value` names for which `known` is false.
fn find_host(value: &Value, known: &impl Fn(&str) -> bool) -> Option<String> {
    let unknown = |uri: &str| remote_host(uri).filter(|host| !known(host));
    match value {
        Value::Array(items) => items.iter().find_map(|item| find_host(item, known)),
        Value::Object(map) => map.iter().find_map(|(key, item)| {
            let named = match item {
                Value::String(uri) if URI_KEYS.contains(&key.as_str()) => unknown(uri),
                // A workspace edit's `changes` is keyed by URI.
                Value::Object(changes) if key == "changes" => {
                    changes.keys().find_map(|uri| unknown(uri))
                }
                _ => None,
            };
            named.or_else(|| find_host(item, known))
        }),
        _ => None,
    }
}

impl Lsp {
    /// Whether the user's own files are on `host`: a workspace folder or an
    /// open document.
    fn works_on(&self, host: &str) -> bool {
        let folders = self.folders.iter().map(|f| path_to_uri(f));
        let documents = self.servers.values().flat_map(|s| s.docs.keys().cloned());
        folders
            .chain(documents)
            .filter_map(|uri| remote_host(&uri))
            .any(|own| own.eq_ignore_ascii_case(host))
    }

    /// Answer a message from server `lang` that must not be acted on; returns
    /// whether `msg` was one.
    pub(crate) fn refuse_remote(
        &mut self,
        lang: &str,
        msg: &Value,
        events: &mut Vec<LspEvent>,
    ) -> bool {
        let id = msg.get("id");
        let method = msg.get("method").and_then(Value::as_str);
        // The reply to `initialize` names no document, and must get through.
        if method.is_none() && id.and_then(Value::as_i64) == Some(INITIALIZE_ID) {
            return false;
        }
        let Some(host) = find_host(msg, &|host| self.works_on(host)) else {
            return false;
        };
        events.push(LspEvent::RefusedHost(host));
        match (method, id) {
            (Some(method), Some(id)) => {
                let reply = if method == "workspace/applyEdit" {
                    json!({"jsonrpc": "2.0", "id": id, "result": {"applied": false}})
                } else {
                    json!({"jsonrpc": "2.0", "id": id,
                           "error": {"code": -32602, "message": "URI on another host"}})
                };
                if let Some(server) = self.servers.get_mut(lang) {
                    server.write_now(&reply);
                }
            }
            (None, Some(id)) => {
                if let Some(id) = id.as_i64() {
                    let empty = json!({"id": id, "result": null});
                    self.handle_response(lang, id, &empty, events);
                }
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::{Lsp, LspEvent};
    use serde_json::{Value, json};
    use std::path::PathBuf;

    fn diagnostics(uri: &str) -> Value {
        json!({"method": "textDocument/publishDiagnostics",
               "params": {"uri": uri, "diagnostics": []}})
    }

    fn apply_edit(uri: &str) -> Value {
        let range = json!({"start": {"line": 0, "character": 0},
                           "end": {"line": 0, "character": 0}});
        json!({"id": 1, "method": "workspace/applyEdit",
               "params": {"edit": {"changes": {uri: [{"range": range, "newText": "x"}]}}}})
    }

    fn handle(lsp: &mut Lsp, message: &Value) -> Vec<LspEvent> {
        let mut events = Vec::new();
        lsp.handle("rust", message, &mut events);
        events
    }

    #[test]
    fn a_server_cannot_send_vix_to_another_computer() {
        let mut lsp = Lsp::new(true, Vec::new(), &[PathBuf::from("/proj")]);
        let uri = "file://fileserver/share/a.rs";
        let location = json!({"id": 7, "result": [{"targetUri": uri}]});
        for message in [diagnostics(uri), apply_edit(uri), location] {
            let events = handle(&mut lsp, &message);
            assert!(
                matches!(events.as_slice(), [LspEvent::RefusedHost(h)] if h == "fileserver"),
                "{message}"
            );
        }
    }

    #[test]
    fn a_workspace_on_another_computer_still_hears_its_server() {
        let mut lsp = Lsp::new(
            true,
            Vec::new(),
            &[PathBuf::from("//fileserver/share/proj")],
        );
        let message = diagnostics("file://FileServer/share/proj/a.rs");
        let events = handle(&mut lsp, &message);
        assert!(matches!(events.as_slice(), [LspEvent::Diagnostics(_)]));
    }
}
