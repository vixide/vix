//! `suggest_edit` (T1053): an MCP client proposes an edit to one file for
//! the user to review. Off unless the server was built with
//! [`crate::Server::with_suggestions`] (`vix --mcp --mcp-suggest`); then
//! `tools/list` shows the tool and a call queues the suggestion as one JSON
//! file in the suggestions folder. It never writes the file itself: the
//! running Vix (or the next one started in the workspace) opens it in the
//! same hunk review as an ACP agent's writes.
//!
//! A suggestion names the file, the content hash `read_buffer` returned for
//! it ([`content_hash`]) and the line ranges to replace. A file that changed
//! since (a different hash) is refused with a hint to read it again; so is a
//! path outside the workspace, a secret file, one the host refuses (read-only
//! paths, an untrusted project) and a result over [`MAX_SUGGESTION_BYTES`].

use std::path::Path;

use serde_json::{Value, json};

use crate::Host;
use crate::tools::ToolError;
use crate::workspace::{read_text, resolve};

/// Tool name: propose an edit for review.
pub const SUGGEST_EDIT: &str = "suggest_edit";

/// The largest file a suggestion may produce (1 MiB).
pub const MAX_SUGGESTION_BYTES: usize = 1024 * 1024;

/// A file's content hash as `read_buffer` reports it and `suggest_edit`
/// expects it back: the 64-bit FNV-1a hash of its bytes, as 16 hex digits.
#[must_use]
pub fn content_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The tool's `tools/list` entry.
#[must_use]
pub fn tool() -> Value {
    json!({
        "name": SUGGEST_EDIT,
        "title": "Suggest edit",
        "description": "Propose replacing line ranges of one file. Nothing is written: the user reviews the suggestion hunk by hunk in Vix and accepts or rejects each. Pass the hash read_buffer returned; if the file changed since, read it again.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path, relative to the workspace root."},
                "hash": {"type": "string", "description": "The file's hash from read_buffer."},
                "edits": {
                    "type": "array",
                    "description": "Non-overlapping replacements. Lines are 1-based and end_line is inclusive; end_line = start_line - 1 inserts before start_line. text replaces the lines with their line ends, so end it with a newline.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "start_line": {"type": "integer", "minimum": 1},
                            "end_line": {"type": "integer", "minimum": 0},
                            "text": {"type": "string"}
                        },
                        "required": ["start_line", "end_line", "text"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["path", "hash", "edits"],
            "additionalProperties": false
        },
        "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false}
    })
}

/// One replacement: lines `start..=end` (1-based; `end = start - 1` inserts).
struct Edit {
    start: usize,
    end: usize,
    text: String,
}

/// The edits in `args`, sorted, or why they are not usable.
fn edits(args: &Value, lines: usize) -> Result<Vec<Edit>, ToolError> {
    let bad = |why: &str| ToolError::Suggestion(format!("edits: {why}"));
    let list = args
        .get("edits")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing array"))?;
    let mut out = Vec::new();
    for e in list {
        let num = |key| {
            e.get(key)
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
        };
        let (Some(start), Some(end), Some(text)) = (
            num("start_line"),
            num("end_line"),
            e.get("text").and_then(Value::as_str),
        ) else {
            return Err(bad("each needs start_line, end_line and text"));
        };
        if start == 0 || end.saturating_add(1) < start || end > lines {
            return Err(bad(&format!(
                "lines {start}..{end} are not in a {lines}-line file"
            )));
        }
        out.push(Edit {
            start,
            end,
            text: text.to_string(),
        });
    }
    out.sort_by_key(|e| (e.start, e.end));
    if out
        .windows(2)
        .any(|w| w.first().map(|a| a.end) >= w.get(1).map(|b| b.start))
    {
        return Err(bad("ranges overlap"));
    }
    Ok(out)
}

/// `text` with `edits` applied.
fn apply(text: &str, edits: &[Edit]) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    let mut next: usize = 1; // the next original line to copy
    for e in edits {
        for l in lines
            .get(next.saturating_sub(1)..e.start.saturating_sub(1))
            .unwrap_or_default()
        {
            out.push_str(l);
        }
        out.push_str(&e.text);
        next = e.end.saturating_add(1);
    }
    for l in lines.get(next.saturating_sub(1)..).unwrap_or_default() {
        out.push_str(l);
    }
    out
}

/// Run `suggest_edit`: check it, then queue it in `dir` as one JSON file
/// (`path`, `base_hash`, the suggested `text`), written whole or not at all.
///
/// # Errors
///
/// A refused or unreadable path, a stale hash, bad edits, a result over
/// [`MAX_SUGGESTION_BYTES`] or a failed write.
pub fn call<H: Host>(root: &Path, host: &H, dir: &Path, args: &Value) -> Result<Value, ToolError> {
    let request = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingPath)?;
    let (path, text) = read_text(root, request).map_err(ToolError::Workspace)?;
    let abs = resolve(root, request).map_err(ToolError::Workspace)?;
    if let Some(why) = host.suggestion_refused(root, &abs) {
        return Err(ToolError::Suggestion(format!("{path}: {why}")));
    }
    let hash = args
        .get("hash")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingArgument("hash"))?;
    let now = content_hash(&text);
    if hash != now {
        return Err(ToolError::Suggestion(format!(
            "{path} changed since it was read (hash {now}, not {hash}): call read_buffer again and redo the edit"
        )));
    }
    let edits = edits(args, text.split_inclusive('\n').count())?;
    let new = apply(&text, &edits);
    if new.len() > MAX_SUGGESTION_BYTES {
        return Err(ToolError::Suggestion(format!(
            "{path}: the suggested file would be {} bytes, over the {MAX_SUGGESTION_BYTES}-byte limit",
            new.len()
        )));
    }
    let io = |e: std::io::Error| ToolError::Suggestion(format!("cannot queue the suggestion: {e}"));
    std::fs::create_dir_all(dir).map_err(io)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let name = format!("{stamp}-{}.json", content_hash(&format!("{path}{new}")));
    let body = json!({"version": 1, "path": path, "base_hash": now, "text": new});
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, body.to_string()).map_err(io)?;
    std::fs::rename(&tmp, dir.join(&name)).map_err(io)?;
    Ok(
        json!({"path": path, "queued": name, "edits": edits.len(), "note": "queued for review in Vix; nothing was written"}),
    )
}

#[cfg(test)]
#[path = "suggest_tests.rs"]
mod tests;
