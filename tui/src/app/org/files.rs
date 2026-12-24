//! How Org commands read and write a file other than the active buffer
//! (T1013): through its open buffer when that has unsaved changes, so neither
//! side's text is lost, and otherwise on disk.

use std::io;
use std::path::Path;

use super::super::App;

impl App {
    /// The index of the tab holding `path`, if one does.
    pub(in crate::app) fn tab_for_path(&self, path: &Path) -> Option<usize> {
        let canonical = crate::authority::current().canonicalize(path).ok();
        self.editor.tabs.iter().position(|t| {
            t.path
                .as_deref()
                .is_some_and(|p| p == path || canonical.as_deref() == Some(p))
        })
    }

    /// The tab holding `path` with unsaved changes, if there is one.
    fn org_unsaved_tab(&self, path: &Path) -> Option<usize> {
        let unsaved = |t: &crate::editor::Tab| t.dirty && t.path.is_some();
        if !self.editor.tabs.iter().any(unsaved) {
            return None;
        }
        self.tab_for_path(path)
            .filter(|&i| self.editor.tabs.get(i).is_some_and(unsaved))
    }

    /// The text of `path` as an Org command sees it: the open buffer's when it
    /// has unsaved changes, else the file's; `None` when there is no file.
    ///
    /// # Errors
    /// The file exists and cannot be read as text.
    pub(in crate::app) fn org_read(&self, path: &Path) -> io::Result<Option<String>> {
        match self
            .org_unsaved_tab(path)
            .and_then(|i| self.editor.tabs.get(i))
        {
            Some(tab) => Ok(Some(tab.text())),
            None => crate::authority::current().read_to_string_if_exists(path),
        }
    }

    /// Replace the text of `path`, which [`App::org_read`] gave as `old`, by
    /// `new`. A buffer with unsaved changes gets it as one undo step and stays
    /// unsaved: saving the user's other changes is theirs to decide. Otherwise
    /// the file is written, and a buffer showing it reloaded.
    ///
    /// # Errors
    /// The buffer is read-only; the file changed since `old` was read, or
    /// Emacs holds its lock (nothing is written then); or the write failed.
    pub(in crate::app) fn org_replace(
        &mut self,
        path: &Path,
        old: Option<&str>,
        new: &str,
    ) -> io::Result<()> {
        let unsaved = self.org_unsaved_tab(path);
        if let Some(tab) = unsaved.and_then(|i| self.editor.tabs.get_mut(i)) {
            if tab.read_only {
                return Err(io::Error::other(t!("status.read_only_blocked").to_string()));
            }
            let line = tab.editor.cursor_line();
            tab.editor.set_content(new);
            tab.editor.set_cursor_line(line);
            return Ok(());
        }
        let auth = crate::authority::current();
        if auth.read_to_string_if_exists(path)?.as_deref() != old {
            let text = t!("msg.org_write_changed", path = path.display());
            return Err(io::Error::other(text.to_string()));
        }
        if old.is_none()
            && let Some(parent) = path.parent()
        {
            auth.create_dir_all(parent)?;
        }
        Self::org_write(path, new.as_bytes())?;
        self.reload_clean_buffers();
        Ok(())
    }

    /// [`App::org_replace`], then show the file; an error goes to Messages and
    /// gives `false`.
    pub(in crate::app) fn org_replace_and_open(
        &mut self,
        path: &Path,
        old: Option<&str>,
        new: &str,
    ) -> bool {
        if let Err(e) = self.org_replace(path, old, new) {
            self.messages
                .error(t!("msg.save_failed", error = e).to_string());
            return false;
        }
        self.show_written_file(path);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app_with, key, template};
    use super::*;
    use crate::app::PromptKind;
    use vix_input::KeyCode;

    /// Type `text` at the start of the active buffer, leaving it unsaved.
    fn type_at_start(app: &mut App, text: &str) {
        let area = app.layout.editor;
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(0);
        assert!(app.editor.insert_str(text, area));
    }

    fn capture_to(app: &mut App, target: &str) {
        app.settings.org_capture_templates = vec![template("f", target, "* thought")];
        app.start_capture_by_key("f");
    }

    #[test]
    fn a_capture_joins_the_unsaved_text_of_an_open_file() {
        let (d, mut app) = app_with(
            "capture-open",
            &[("in.org", "* old\n:PROPERTIES:\n:ID: n1\n:END:\n")],
        );
        let file = d.join("in.org");
        let disk = std::fs::read_to_string(&file).unwrap();
        type_at_start(&mut app, "typed\n");
        app.editor.new_tab_with_content("elsewhere");
        for target in ["file:in.org", "file+headline:in.org#New", "id:n1"] {
            capture_to(&mut app, target);
        }
        let tab = app.editor.active_tab().unwrap();
        let text = tab.text();
        assert!(tab.dirty && text.starts_with("typed\n"), "{text}");
        assert_eq!(text.matches("thought").count(), 3, "{text}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), disk);
        app.run_action("edit.undo");
        let text = app.editor.active_tab().unwrap().text();
        assert_eq!(text.matches("thought").count(), 2, "one step each: {text}");
    }

    #[test]
    fn a_capture_shows_in_a_buffer_without_changes_at_once() {
        let (d, mut app) = app_with("capture-clean", &[("in.org", "* old\n")]);
        capture_to(&mut app, "file:in.org");
        let tab = app.editor.active_tab().unwrap();
        assert!(!tab.dirty);
        assert!(tab.text().contains("thought"));
        assert_eq!(
            std::fs::read_to_string(d.join("in.org")).unwrap(),
            tab.text()
        );
    }

    #[test]
    fn a_read_only_buffer_with_changes_refuses_and_keeps_the_capture() {
        let (_d, mut app) = app_with("capture-locked", &[("in.org", "* old\n")]);
        type_at_start(&mut app, "typed\n");
        app.editor.active_tab_mut().unwrap().read_only = true;
        capture_to(&mut app, "file:in.org");
        let prompt = app.prompt.as_ref().unwrap();
        assert_eq!(prompt.kind, PromptKind::OrgCaptureReview);
        assert_eq!(app.editor.active_tab().unwrap().text(), "typed\n* old\n");
    }

    #[test]
    fn a_file_changed_since_it_was_read_is_not_written() {
        let (d, mut app) = app_with("org-changed", &[("a.org", "* a\n"), ("b.org", "* b\n")]);
        let file = d.join("b.org");
        let old = app.org_read(&file).unwrap();
        std::fs::write(&file, "* other\n").unwrap();
        let e = app
            .org_replace(&file, old.as_deref(), "* mine\n")
            .unwrap_err();
        let want = t!("msg.org_write_changed", path = file.display());
        assert_eq!(e.to_string(), want.to_string());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "* other\n");
        // A file made meanwhile counts as changed too.
        assert!(app.org_replace(&file, None, "* mine\n").is_err());
    }

    #[test]
    fn archiving_joins_the_unsaved_text_of_an_open_archive() {
        let files = [("a.org_archive", "* old\n"), ("a.org", "* one\n* two\n")];
        let (d, mut app) = app_with("archive-open", &files);
        type_at_start(&mut app, "typed\n");
        app.open_path(&d.join("a.org"), false);
        app.org_action("org.archive.subtree");
        assert_eq!(app.editor.active_tab().unwrap().text(), "* two\n");
        app.open_path(&d.join("a.org_archive"), false);
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.starts_with("typed\n* old\n"), "{text}");
        assert!(text.contains("* one"), "{text}");
        let disk = std::fs::read_to_string(d.join("a.org_archive")).unwrap();
        assert_eq!(disk, "* old\n");
    }

    #[test]
    fn the_agenda_reads_and_changes_unsaved_buffers() {
        let (d, mut app) = app_with("agenda-open", &[("t.org", "* TODO saved\n")]);
        type_at_start(&mut app, "* TODO typed\n");
        app.org_action("org.agenda.todo");
        let agenda = app.editor.active_tab().unwrap().text();
        let line = agenda.lines().position(|l| l.contains("typed")).unwrap();
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(line);
        assert!(app.org_view_key(key(KeyCode::Char('t'))));
        app.open_path(&d.join("t.org"), false);
        let text = app.editor.active_tab().unwrap().text();
        assert!(!text.contains("TODO typed"), "{text}");
        assert!(text.contains("* TODO saved"), "{text}");
        let disk = std::fs::read_to_string(d.join("t.org")).unwrap();
        assert_eq!(disk, "* TODO saved\n");
    }

    /// The agenda's line numbers go stale when its files change: `t` then
    /// refreshes it instead of changing whatever is on that line now.
    #[test]
    fn the_agenda_does_not_change_another_task_after_an_edit() {
        let (d, mut app) = app_with("agenda-stale", &[("t.org", "* TODO one\n* TODO two\n")]);
        app.org_action("org.agenda.todo");
        let agenda = app.editor.active_tab().unwrap().text();
        let line = agenda.lines().position(|l| l.contains("two")).unwrap();
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(line);
        let moved = "* TODO zero\n* TODO one\n* TODO two\n";
        std::fs::write(d.join("t.org"), moved).unwrap();
        assert!(app.org_view_key(key(KeyCode::Char('t'))));
        assert_eq!(std::fs::read_to_string(d.join("t.org")).unwrap(), moved);
        assert_eq!(app.status, t!("status.org_agenda_refreshed").to_string());
        assert!(app.editor.active_tab().unwrap().text().contains("zero"));
        assert!(app.org_view_key(key(KeyCode::Char('t'))));
        assert_ne!(std::fs::read_to_string(d.join("t.org")).unwrap(), moved);
    }
}
