//! The settings groups of a single toggle each (T149's flattened groups):
//! kept apart from the groups they sit beside so those stay under
//! `clippy::struct_excessive_bools`'s limit of three.
//!
//! Spec: `crates/vix-settings/spec/index.md`.

use serde::{Deserialize, Serialize};

/// What the editor's scroll bar shows beyond the thumb (T578). Kept apart from
/// [`ViewportSettings`](crate::ViewportSettings), which is already at `clippy::struct_excessive_bools`'s
/// limit of three.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ScrollbarSettings {
    /// Mark the scroll bar track where git changes, diagnostics and search
    /// matches are.
    pub show_scrollbar_markers: bool,
}

impl Default for ScrollbarSettings {
    fn default() -> Self {
        ScrollbarSettings {
            show_scrollbar_markers: true,
        }
    }
}

/// The row-and-column grids (`vix-data-grid`, T1031).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct GridSettings {
    /// Draw the checkbox column in Org Column View, so its rows can be
    /// selected with Space, Ctrl+A or a click (T1031). Off by default; the
    /// Table Editor and the database results grid always have it.
    pub column_view_checkboxes: bool,
}

/// The integrated terminal's toggles (T1038).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct TerminalSettings {
    /// Start zsh, bash and fish in Vix's terminal with Vix's shell
    /// integration (T1038), so each prompt is marked with whether its command
    /// succeeded and Terminal → Previous/Next Command, Select Command Output
    /// and Copy Last Command Output work. Given through the shell's own startup
    /// options and environment (`ZDOTDIR`, `--init-file`, `-C`); the user's
    /// own startup files still run and are never edited. On by default; read
    /// when a terminal opens.
    pub terminal_shell_integration: bool,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        TerminalSettings {
            terminal_shell_integration: true,
        }
    }
}
