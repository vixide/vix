//! Turning a model's reply into the text a destination takes.

use vix_ai_core::reply::{for_file, without_think};

use crate::app::{AiDest, AiTarget, App};

impl App {
    /// `reply` as `dest` takes it: out of any inline reasoning, and for a
    /// file or a commit message out of a fence around all of it.
    pub(super) fn cleaned_reply<'a>(&self, dest: AiDest, reply: &'a str) -> &'a str {
        let text = match dest {
            AiDest::Replace { tab, target } | AiDest::Diff { tab, target } => {
                for_file(reply, &self.ai_target_text(tab, target))
            }
            AiDest::InsertBeforeLine { .. } => for_file(reply, ""),
            #[cfg(feature = "git")]
            AiDest::GitCommitMessage => for_file(reply, ""),
            _ => without_think(reply),
        };
        text.trim_end_matches('\n')
    }

    /// The text `target` names in tab `tab_idx`, clamped to the buffer as
    /// `apply_ai_replace` does.
    fn ai_target_text(&self, tab_idx: usize, target: AiTarget) -> String {
        let Some(tab) = self.editor.tabs.get(tab_idx) else {
            return String::new();
        };
        let content = tab.editor.get_content();
        match target {
            AiTarget::Whole => content,
            AiTarget::Range(start, end) => content
                .chars()
                .skip(start)
                .take(end.saturating_sub(start))
                .collect(),
        }
    }

    /// `reply` (already stripped of its own trailing newlines) followed by the
    /// line breaks that ended the text it is about to replace. A model reply
    /// rarely ends the way the original did, and without this a whole-buffer
    /// or whole-line replacement silently dropped the file's final newline.
    pub(super) fn with_original_line_breaks(
        &self,
        tab_idx: usize,
        target: AiTarget,
        reply: &str,
    ) -> String {
        let old = self.ai_target_text(tab_idx, target);
        let kept = old.chars().rev().take_while(|c| *c == '\n').count();
        let mut out = reply.to_string();
        out.extend(std::iter::repeat_n('\n', kept));
        out
    }
}
