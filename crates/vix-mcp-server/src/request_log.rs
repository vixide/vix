//! The MCP request log (T1067): one JSON line per request, appended to a file
//! in Vix's state folder: the time, the method, the tool, the path or
//! connection it named, how many secrets were redacted, and the outcome. Never
//! file contents, arguments' text or secrets. The file is created owner-only
//! (0600 on Unix); past [`MAX_LOG_BYTES`] it is moved to `<name>.1` (the one
//! older file kept) and a new one begun. Writing is best-effort: a log that
//! cannot be written never fails a request.

use std::io::Write as _;
use std::path::PathBuf;

use serde_json::{Value, json};

/// The size past which the log is rotated (1 MiB).
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// Where requests are logged.
#[derive(Debug, Clone)]
pub struct RequestLog {
    path: PathBuf,
    cap: u64,
}

impl RequestLog {
    /// A log at `path`, rotated past [`MAX_LOG_BYTES`].
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            cap: MAX_LOG_BYTES,
        }
    }

    /// The same log, rotated past `cap` bytes (tests).
    #[must_use]
    pub fn with_cap(mut self, cap: u64) -> Self {
        self.cap = cap;
        self
    }

    /// The log file.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Append one entry: `method`, and from `params` only the tool name and
    /// the `path`, `uri` or `connection` argument, with `redacted` and
    /// whether the request succeeded.
    pub fn record(&self, method: &str, params: &Value, ok: bool, redacted: usize) {
        let args = params.get("arguments").unwrap_or(params);
        let pick = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_string);
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut entry =
            json!({"time": time, "method": method, "outcome": if ok { "ok" } else { "error" }});
        if let Some(map) = entry.as_object_mut() {
            if let Some(tool) = params.get("name").and_then(Value::as_str) {
                map.insert("tool".into(), json!(tool));
            }
            for key in ["path", "uri", "connection"] {
                if let Some(v) = pick(key) {
                    map.insert(key.into(), json!(v));
                }
            }
            if redacted > 0 {
                map.insert("redacted".into(), json!(redacted));
            }
        }
        let _ = self.append(&entry.to_string());
    }

    fn append(&self, line: &str) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() > self.cap) {
            let mut old = self.path.clone().into_os_string();
            old.push(".1");
            std::fs::rename(&self.path, old)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&self.path)?;
        writeln!(file, "{line}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Host, HostError, Server, Table};
    use std::path::Path;

    struct Fake;
    impl Host for Fake {
        fn open_buffers(&self, _root: &Path) -> Vec<PathBuf> {
            Vec::new()
        }
        fn sqlite_schema(&self, _path: &Path) -> Option<Result<Vec<Table>, HostError>> {
            None
        }
    }

    /// The log holds the request's shape (time, method, tool, path, outcome,
    /// the redaction count) and nothing of the file, is owner-only, and
    /// rotates past its cap.
    #[test]
    fn the_log_holds_no_content_and_rotates() {
        let root =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-mcp-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let secret = format!("gh{}_{}", "p", "A1b2".repeat(9));
        std::fs::write(
            root.join("notes.txt"),
            format!("the token is {secret}\nand a private word: zebra\n"),
        )
        .unwrap();
        let log_path = root.join("state/mcp-requests.log");
        let mut s = Server::new(&root, Fake, "1")
            .unwrap()
            .with_request_log(RequestLog::new(log_path.clone()).with_cap(600));
        s.handle(&json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}));
        let reply = s
            .handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "read_buffer", "arguments": {"path": "notes.txt"}}}))
            .unwrap();
        let text = reply.to_string();
        assert!(
            !text.contains(&secret) && text.contains("redacted by vix"),
            "{text}"
        );
        s.handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "read_buffer", "arguments": {"path": ".env"}}}));
        let log = std::fs::read_to_string(&log_path).unwrap();
        assert!(
            log.contains("\"tool\":\"read_buffer\"") && log.contains("\"path\":\"notes.txt\""),
            "{log}"
        );
        assert!(
            log.contains("\"redacted\":1") && log.contains("\"outcome\":\"error\""),
            "{log}"
        );
        assert!(
            !log.contains(&secret) && !log.contains("zebra"),
            "no content: {log}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                std::fs::metadata(&log_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        for i in 3..40 {
            s.handle(&json!({"jsonrpc": "2.0", "id": i, "method": "ping"}));
        }
        let mut old = log_path.clone().into_os_string();
        old.push(".1");
        assert!(std::path::Path::new(&old).exists(), "rotated");
        assert!(std::fs::metadata(&log_path).unwrap().len() <= 700);
        let _ = std::fs::remove_dir_all(&root);
    }
}
