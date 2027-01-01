//! The settings that belong to no other group.

use serde::{Deserialize, Serialize};

/// The Git change marks beside the editor's lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffGutter {
    /// Marked.
    #[default]
    Shown,
    /// Not marked.
    Hidden,
}

/// Independent toggles that don't share a natural sibling group (T149):
/// ephemeral preview tabs, sticky search highlights, and two about AI replies.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct MiscSettings {
    /// Open single-clicked / arrow-scanned files in an ephemeral preview tab.
    pub preview_tabs: bool,
    /// Whether lines that differ from Git are marked in the editor gutter
    /// (View: Toggle Diff Gutter).
    pub diff_gutter: DiffGutter,
    /// Keep search-match highlights visible after the Find box closes ("sticky"
    /// highlights), until they are explicitly toggled off. When false, closing
    /// Find clears the highlights.
    pub sticky_search_highlight: bool,
    /// Review AI replace transforms (Annotate / Improve) as an accept/reject diff
    /// before applying, instead of overwriting the text immediately. On by default.
    pub ai_diff_review: bool,
    /// The longest reply an AI HTTP provider may send, in tokens. `0` (the
    /// default) leaves the provider's own limit; Anthropic needs one, and gets
    /// 16,000. The `cli` provider has its own settings for this.
    pub ai_max_tokens: u32,
    /// Saved undo histories and Local History snapshots older than this many
    /// days are removed at startup (labelled snapshots stay). `0` keeps them
    /// however old.
    pub history_max_days: u32,
    /// The most disk, in megabytes, that saved undo histories and Local
    /// History together may use; the oldest are removed first. `0` sets no
    /// limit.
    pub history_max_mb: u32,
}

impl Default for MiscSettings {
    fn default() -> Self {
        MiscSettings {
            preview_tabs: true,
            diff_gutter: DiffGutter::Shown,
            sticky_search_highlight: true,
            ai_diff_review: true,
            ai_max_tokens: 0,
            history_max_days: 180,
            history_max_mb: 500,
        }
    }
}
