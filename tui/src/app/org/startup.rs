//! An Org file opens as its `#+STARTUP:` asks (T1015): `overview`,
//! `content` or `showall` folds it as Emacs Org shows it
//! (`vix_org::startup_folds`); with no such word, or `showeverything`,
//! nothing is folded.

use crate::app::App;

impl App {
    /// After opening a file (`opened_new`: not already open in a tab), fold
    /// an `.org` buffer as its `#+STARTUP:` visibility asks.
    pub(in crate::app) fn org_apply_startup(&mut self, opened_new: bool) {
        if !opened_new {
            return;
        }
        let Some(t) = self.active_org_tab_mut() else {
            return;
        };
        let text = t.editor.code_ref().get_content();
        let folds = crate::org::startup_folds(&text);
        if folds.is_empty() {
            return;
        }
        let lines: Vec<&str> = text.split('\n').collect();
        t.editor.set_fold_ranges(crate::org::fold_ranges(&lines));
        for (start, end) in folds {
            t.editor.toggle_manual_fold(start, end);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::settings::Settings;

    /// Opening a file with `#+STARTUP: overview` folds its top-level subtrees;
    /// one without shows everything.
    #[test]
    fn an_org_file_opens_folded_as_its_startup_asks() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-org-startup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("o.org"),
            "#+STARTUP: overview\n* A\nbody\n* B\nmore\n",
        )
        .unwrap();
        std::fs::write(dir.join("p.org"), "* A\nbody\n").unwrap();
        let mut app =
            App::new(dir.clone(), Settings::default()).with_session_path(dir.join("s.toml"));
        app.open_initial(&dir.join("o.org"));
        let editor = &app.editor.active_tab().unwrap().editor;
        assert!(
            editor.is_line_hidden(2) && editor.is_line_hidden(4),
            "bodies folded"
        );
        assert!(!editor.is_line_hidden(3), "the second headline shows");
        app.open_initial(&dir.join("p.org"));
        assert!(
            !app.editor.active_tab().unwrap().editor.has_folds(),
            "nothing folded by default"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
