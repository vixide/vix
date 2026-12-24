//! Per-document pull diagnostics (T619): `textDocument/diagnostic` after
//! `didOpen`, after a debounced `didChange`, and on
//! `workspace/diagnostic/refresh`, merged into the same per-(file, server)
//! map push diagnostics fill. See `spec/index.md` § Pull diagnostics.

use std::time::{Duration, Instant};

use serde_json::Value;
use vix_lsp_core::message::{self, DiagnosticReport};

use crate::replace::{SERVER_CANCELLED, error_code};
use crate::{Lsp, LspEvent, Pending, canonical, report_items, uri_to_path};

/// How long after the last `didChange` to a document its pull is sent, so a
/// burst of keystrokes sends one request.
pub(crate) const PULL_DEBOUNCE: Duration = Duration::from_millis(250);

impl Lsp {
    /// Ask server `lang` for `uri`'s diagnostics now, with the last report's
    /// `resultId` as `previousResultId`. Nothing is sent when the document is
    /// not open on that server.
    pub(crate) fn pull_diagnostics(&mut self, lang: &str, uri: &str) {
        self.pull_due.remove(&(lang.to_string(), uri.to_string()));
        let Some(server) = self.servers.get_mut(lang) else {
            return;
        };
        if !server.docs.contains_key(uri) {
            return;
        }
        let previous = server.diagnostic_result_ids.get(uri).map(String::as_str);
        let params = message::document_diagnostic_params(uri, previous);
        server.ask(
            Pending::DocumentDiagnostics,
            "textDocument/diagnostic",
            uri,
            Some(&uri_to_path(uri)),
            &params,
        );
    }

    /// Pull `uri`'s diagnostics from `lang` once [`PULL_DEBOUNCE`] has passed
    /// without a further change.
    pub(crate) fn schedule_pull(&mut self, lang: &str, uri: &str) {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: PULL_DEBOUNCE is the constant 250 ms, so now plus it cannot overflow an Instant"
        )]
        let due = Instant::now() + PULL_DEBOUNCE;
        self.pull_due
            .insert((lang.to_string(), uri.to_string()), due);
    }

    /// Pull every document open on `lang` now (after `initialize`).
    pub(crate) fn pull_all_open(&mut self, lang: &str) {
        for uri in self.pullable(lang) {
            self.pull_diagnostics(lang, &uri);
        }
    }

    /// Pull every document open on `lang` within [`PULL_DEBOUNCE`] (on
    /// `workspace/diagnostic/refresh`). A pull already scheduled keeps its
    /// time, so a server that asks at every keystroke (rust-analyzer does)
    /// causes one pull per pause, and one that asks all the time still gets
    /// its pulls.
    pub(crate) fn schedule_all_open(&mut self, lang: &str) {
        for uri in self.pullable(lang) {
            self.schedule_pull_unless_due(lang, &uri);
        }
    }

    /// The server gave up a pull of `uri` (`ServerCancelled`): ask again after
    /// the debounce, unless it says not to (`retriggerRequest: false`).
    pub(crate) fn pull_again_if_given_up(&mut self, lang: &str, uri: &str, msg: &Value) {
        let again = msg.pointer("/error/data/retriggerRequest");
        if error_code(msg) == Some(SERVER_CANCELLED) && again != Some(&Value::Bool(false)) {
            self.schedule_pull_unless_due(lang, uri);
        }
    }

    /// Schedule a pull of `uri` unless one is scheduled already.
    fn schedule_pull_unless_due(&mut self, lang: &str, uri: &str) {
        let key = (lang.to_string(), uri.to_string());
        if !self.pull_due.contains_key(&key) {
            self.schedule_pull(lang, uri);
        }
    }

    /// The documents open on `lang`, in order, when it offers pulls.
    fn pullable(&self, lang: &str) -> Vec<String> {
        let mut uris: Vec<String> = self
            .servers
            .get(lang)
            .filter(|server| server.diagnostic_provider)
            .map_or_default(|server| server.docs.keys().cloned().collect());
        uris.sort();
        uris
    }

    /// Send every debounced pull whose time has come (called by [`Lsp::poll`]).
    pub(crate) fn send_due_pulls(&mut self) {
        if self.pull_due.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut due: Vec<(String, String)> = self
            .pull_due
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(key, _)| key.clone())
            .collect();
        due.sort();
        for (lang, uri) in due {
            self.pull_diagnostics(&lang, &uri);
        }
    }

    /// Apply a current `textDocument/diagnostic` reply for `uri` from `lang`:
    /// a full report replaces that server's diagnostics for the file, an
    /// unchanged one keeps them; either way its `resultId` is kept for the
    /// next pull. Related documents' reports merge the same way.
    pub(crate) fn apply_pull_reply(
        &mut self,
        lang: &str,
        uri: &str,
        result: &Value,
        events: &mut Vec<LspEvent>,
    ) {
        let Some((main, related)) = message::parse_document_diagnostic_report(result) else {
            return;
        };
        self.apply_report(lang, uri, main, report_items(result, "items"), events);
        for (other, report) in related {
            let raw = result
                .get("relatedDocuments")
                .and_then(|docs| docs.get(&other))
                .map_or_default(|r| report_items(r, "items"));
            self.apply_report(lang, &other, report, raw, events);
        }
    }

    /// Apply one document's report (see [`Lsp::apply_pull_reply`]).
    fn apply_report(
        &mut self,
        lang: &str,
        uri: &str,
        report: DiagnosticReport,
        raw: Vec<Value>,
        events: &mut Vec<LspEvent>,
    ) {
        let result_id = match report {
            DiagnosticReport::Full { result_id, items } => {
                let path = canonical(&uri_to_path(uri));
                self.set_diagnostics(lang, &path, items, raw);
                events.push(LspEvent::Diagnostics(path));
                result_id
            }
            DiagnosticReport::Unchanged { result_id } => Some(result_id),
            // `DiagnosticReport` is `#[non_exhaustive]`.
            _ => None,
        };
        let Some(server) = self.servers.get_mut(lang) else {
            return;
        };
        match result_id {
            Some(id) => {
                server.diagnostic_result_ids.insert(uri.to_string(), id);
            }
            None => {
                server.diagnostic_result_ids.remove(uri);
            }
        }
    }
}
