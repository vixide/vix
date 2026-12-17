//! A sparse tree by tags (Org `C-c / m`): prompt for a tag query such as
//! `+work-boss`, then fold every subtree with no headline whose own tags
//! match it (`vix_org::tags_tree_folds`; no tag inheritance).

use crate::app::{App, Prompt, PromptKind};

impl App {
    /// Ask for the tag query of a sparse tree by tags.
    pub(in crate::app) fn org_sparse_tags_prompt(&mut self) {
        if self.editor.active_tab().is_some() {
            self.prompt = Some(Prompt::new(
                PromptKind::OrgSparseTags,
                t!("prompt.org_sparse_tags").to_string(),
            ));
        }
    }

    /// Fold the buffer into a sparse tree of the headlines whose tags match
    /// `query` (an empty one keeps every tagged headline).
    pub(in crate::app) fn org_sparse_tags(&mut self, query: &str) {
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        let folds = crate::org::tags_tree_folds(&tab.editor.get_content(), query);
        self.org_apply_sparse(&folds);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::PromptKind;
    use crate::app::cov4::{app_at, temp};

    /// Org → Show/Hide → Sparse Tree by Tags… prompts, then folds the
    /// subtrees whose headlines do not match.
    #[test]
    fn a_tag_query_folds_the_rest_of_the_buffer() {
        let dir = temp("org-sparse-tags");
        std::fs::write(dir.join("t.org"), "* Work :work:\nbody\n* Home\nmore\n").unwrap();
        let mut app = app_at(&dir);
        app.open_initial(&dir.join("t.org"));
        app.org_action("org.sparse.tags");
        assert!(
            app.prompt
                .as_ref()
                .is_some_and(|p| p.kind == PromptKind::OrgSparseTags)
        );
        app.prompt = None;
        app.accept_org_prompt(PromptKind::OrgSparseTags, "work");
        let editor = &app.editor.active_tab().unwrap().editor;
        assert!(editor.is_line_hidden(3), "Home's body is folded");
        assert!(!editor.is_line_hidden(1), "Work's body shows");
    }
}
