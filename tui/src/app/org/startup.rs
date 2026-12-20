//! An Org file opens as its `#+STARTUP:` asks (T1015): `overview`,
//! `content` or `showall` folds it as Emacs Org shows it
//! (`vix_org::startup_folds`); with no such word, or `showeverything`,
//! nothing is folded. And the Org settings the library reads are handed to it
//! here (`org_todo_keywords`, T1010).

use crate::app::App;

impl App {
    /// Give the Org library this thread's default TODO keyword sets, from the
    /// `org_todo_keywords` setting (a file's own `#+TODO` lines still win).
    pub(in crate::app) fn org_apply_settings(&self) {
        // Not Org, but applied wherever settings are (T1025).
        vix_editor_core::code::set_default_undo_pause(std::time::Duration::from_millis(
            self.settings.editor_behavior.undo_pause_ms,
        ));
        crate::org::set_default_todo_keywords(Some(&self.settings.org_todo_keywords));
        crate::org::set_default_logging(
            self.settings.org_log_done,
            self.settings.org_log_into_drawer,
        );
    }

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

    /// The `org_todo_keywords` setting is the keyword set of a file that
    /// declares none, from startup and after a settings change; `org_log_done`
    /// stamps `CLOSED:` the same way.
    #[test]
    fn the_todo_keywords_setting_is_the_default_set() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-org-kw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut settings = Settings::default();
        settings.org_todo_keywords = "TODO NEXT | DONE".into();
        let mut app = App::new(dir.clone(), settings.clone()).with_session_path(dir.join("s.toml"));
        let next = crate::org::cycle_todo_at("* TODO x\n", 0, "2026-12-14 Mon 09:00");
        assert_eq!(next.as_deref(), Some("* NEXT x\n"), "TODO steps to NEXT");
        app.apply_settings(&settings, Settings::default());
        let done = crate::org::cycle_todo_at("* TODO x\n", 0, "2026-12-14 Mon 09:00").unwrap();
        assert!(done.starts_with("* DONE x"), "back to TODO | DONE: {done}");
        assert!(!done.contains("CLOSED:"), "org_log_done is off by default");
        let mut logging = Settings::default();
        logging.org_log_done = true;
        logging.org_log_into_drawer = true;
        app.apply_settings(&Settings::default(), logging);
        let closed = crate::org::cycle_todo_at("* TODO x\n", 0, "2026-12-14 Mon 09:00").unwrap();
        assert!(
            closed.contains("CLOSED: [2026-12-14 Mon 09:00]"),
            "org_log_done: {closed}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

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
