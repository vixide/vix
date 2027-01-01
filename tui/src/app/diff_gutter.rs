//! **View → Toggle Diff Gutter**: the Git change marks beside the lines.

use super::App;
use crate::settings::DiffGutter;

impl App {
    /// Whether the change marks are switched off.
    pub(super) fn diff_gutter_hidden(&self) -> bool {
        self.settings.misc.diff_gutter == DiffGutter::Hidden
    }

    /// Show or hide the change marks, in every open file, and remember it.
    pub(super) fn toggle_diff_gutter(&mut self) {
        let show = self.diff_gutter_hidden();
        self.settings.misc.diff_gutter = if show {
            DiffGutter::Shown
        } else {
            DiffGutter::Hidden
        };
        // Forget the last marking so the next redraw draws it again.
        #[cfg(feature = "git")]
        {
            self.git_gutter_cache_key = None;
        }
        if !show {
            for tab in &mut self.editor.tabs {
                tab.editor.clear_gutter_marks();
            }
        }
        self.refresh_git_gutter();
        self.status = if show {
            t!("status.diff_gutter_on")
        } else {
            t!("status.diff_gutter_off")
        }
        .to_string();
        self.store_settings_or_warn();
    }
}
