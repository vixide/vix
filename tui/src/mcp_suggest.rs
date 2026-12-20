//! The App side of MCP `suggest_edit` (T1053): where suggestions queue, and
//! which files they may not touch. Owning spec: `spec/mcp-server`.

use std::path::{Path, PathBuf};

use crate::settings::Settings;

/// Where `vix --mcp --mcp-suggest` queues suggestions, under the workspace root.
pub const QUEUE_DIR: &str = ".vix/suggestions";

/// Why a suggestion to `path` is refused: it is under a `read_only_paths`
/// glob of the settings at `settings` (or the user's own; defaults when there
/// is no file). Read only, never created.
#[must_use]
pub fn read_only(settings: Option<PathBuf>, path: &Path) -> Option<String> {
    let loaded = settings
        .or_else(Settings::config_path)
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| toml::from_str::<Settings>(&text).ok())
        .unwrap_or_default();
    let globs = vix_fileops::PathPatterns::new(&loaded.editor_behavior.read_only_paths);
    globs
        .matches(path)
        .then(|| "under a read_only_paths glob in Vix's settings".to_string())
}

/// The log file `vix --mcp` appends requests to, in Vix's state folder.
pub const REQUEST_LOG_NAME: &str = "mcp-requests.log";

/// Whether `vix --mcp` logs requests: the `mcp_request_log` setting of the
/// settings at `settings` (or the user's own; on when there is no file).
#[must_use]
pub fn request_log_on(settings: Option<PathBuf>) -> bool {
    settings
        .or_else(Settings::config_path)
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| toml::from_str::<Settings>(&text).ok())
        .unwrap_or_default()
        .mcp_request_log
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_glob_refuses_and_other_paths_pass() {
        let dir = crate::app::cov4::temp("mcp-suggest-ro");
        let config = dir.join("config.toml");
        std::fs::write(&config, "read_only_paths = [\"**/vendor/**\"]\n").unwrap();
        assert!(read_only(Some(config.clone()), &dir.join("vendor/x.rs")).is_some());
        assert_eq!(read_only(Some(config), &dir.join("src/x.rs")), None);
    }

    #[test]
    fn the_request_log_is_on_unless_turned_off() {
        let dir = crate::app::cov4::temp("mcp-request-log-setting");
        let config = dir.join("config.toml");
        std::fs::write(&config, "").unwrap();
        assert!(request_log_on(Some(config.clone())));
        std::fs::write(&config, "mcp_request_log = false\n").unwrap();
        assert!(!request_log_on(Some(config)));
    }
}
