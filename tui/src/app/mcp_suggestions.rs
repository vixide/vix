//! Suggestions queued by MCP clients (`vix --mcp --mcp-suggest`, T1053) open
//! here, one at a time, in the same pending review as a coding agent's write
//! (`acp_write`): nothing is applied until the user accepts hunks. The
//! queue (`.vix/suggestions/` under the workspace root) is looked at with the
//! once-a-second file check, so a suggestion made while Vix runs opens within
//! a second, and one made while it was closed opens at the next start. A
//! suggestion leaves the queue when it is taken: opened for review, refused
//! (outside the workspace, a secret) or stale (the file changed since the
//! client read it). Owning spec: `spec/mcp-server`, "Suggested edits".

use std::path::PathBuf;

use crate::app::App;

/// The largest queued suggestion read (the server caps the text at 1 MiB).
const MAX_QUEUED: u64 = 4 * 1024 * 1024;

impl App {
    /// Open the oldest queued MCP suggestion for review, unless a review is
    /// already open or the queue is empty.
    pub(super) fn mcp_take_suggestion(&mut self) {
        // The queue is written beside the files, by a server on their machine.
        // A folder of the same path here is another workspace's (T1081).
        if self.ai_diff.is_some() || !crate::authority::current().is_local() {
            return;
        }
        let dir = self.root.join(crate::mcp::suggest::QUEUE_DIR);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        let mut queued: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "json")
                    && p.file_name()
                        .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
            })
            .collect();
        queued.sort();
        let Some(file) = queued.into_iter().next() else {
            return;
        };
        let body = vix_fileops::read_text_guarded(&file, MAX_QUEUED).map(|f| f.text);
        // Taken either way: a bad or refused suggestion must not come back.
        let _ = std::fs::remove_file(&file);
        let Some((path, base, text)) = body.ok().and_then(|b| parse(&b)) else {
            return;
        };
        let abs = self.root.join(&path);
        let current = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(abs.as_path()))
            .map(crate::editor::Tab::text)
            .or_else(|| {
                vix_fileops::read_text_guarded(&abs, MAX_QUEUED)
                    .ok()
                    .map(|f| f.text)
            });
        if current
            .as_deref()
            .map(vix_mcp_server::suggest::content_hash)
            != Some(base)
        {
            self.status = t!("status.mcp_suggestion_stale", path = path).to_string();
            return;
        }
        if let Some(why) = self.acp_write(&abs.to_string_lossy(), &text) {
            self.status = t!("status.acp_refused", path = format!("{path} ({why})")).to_string();
        }
    }
}

/// A queued suggestion's `path`, `base_hash` and `text`.
fn parse(body: &str) -> Option<(String, String, String)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let s = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    Some((s("path")?, s("base_hash")?, s("text")?))
}

#[cfg(test)]
#[path = "mcp_suggestions_tests.rs"]
mod tests;
