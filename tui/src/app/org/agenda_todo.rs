//! The agenda's `t` key: change the state of the task under the cursor in the
//! file it comes from.

use super::super::App;

impl App {
    /// Org agenda `t`: cycle the TODO state of the task on the cursor line in its
    /// source `.org` file, then reload any open buffer for that file and rebuild
    /// the agenda. Returns `true` if the key was consumed — only when the active
    /// buffer is the current agenda view (so `t` types normally elsewhere).
    pub(super) fn agenda_todo_at_cursor(&mut self) -> bool {
        if self.agenda.is_none() {
            return false;
        }
        let Some(tab) = self.editor.active_tab() else {
            return false;
        };
        let cur_text = tab.text();
        let line = tab.editor.cursor_line();
        // Confirm the active buffer is still the agenda, and locate the task.
        let target = match &self.agenda {
            Some(view) if view.rendered == cur_text => view
                .line_map
                .get(line)
                .copied()
                .flatten()
                .and_then(|idx| view.items.get(idx).cloned()),
            _ => return false,
        };
        let Some((path, src_line)) = target else {
            self.status = t!("status.org_agenda_no_task").to_string();
            return true;
        };
        let Ok(Some(content)) = self.org_read(&path) else {
            self.status = t!("status.org_agenda_error").to_string();
            return true;
        };
        // Its line numbers are from when it was built: after an edit they may
        // name another task (T1013).
        if self.agenda_is_stale() {
            self.rebuild_agenda(line);
            self.status = t!("status.org_agenda_refreshed").to_string();
            return true;
        }
        let Some(new) = Self::cycle_todo_now(&content, src_line) else {
            self.status = t!("status.org_not_headline").to_string();
            return true;
        };
        if let Err(e) = self.org_replace(&path, Some(&content), &new) {
            self.messages.error(e.to_string());
            self.status = t!("status.org_agenda_error").to_string();
            return true;
        }
        self.rebuild_agenda(line);
        self.status = t!("status.org_agenda_toggled").to_string();
        true
    }

    /// Whether the agenda's files changed since it was built.
    fn agenda_is_stale(&self) -> bool {
        self.agenda.as_ref().is_some_and(|old| {
            let (_, new, _) = self.build_view(&old.kind);
            new.rendered != old.rendered || new.items != old.items
        })
    }
}
