//! Pasted text (T1165, T1170). A paste is never replayed as keys: it goes
//! into the text input that has the focus, or it is dropped. A question, a
//! confirmation, a list and the grid read single letters as commands, so
//! text pasted at them must not reach them.

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::compare::review::Screen;
use super::{Browser, FORM_FIELDS, FORM_KIND, Pages, Pane, View, conn_string};

impl Browser {
    /// Offer a bracketed paste to the overlay. The text goes into the input
    /// that has the focus — the SQL editor, a prompt or a filter — or is
    /// dropped: it is never read as commands, so it cannot answer a question
    /// or a confirmation, submit a prompt, or act on a list or the grid
    /// (T1170). A one-line field takes no line break or tab (trailing ones are
    /// cut; a paste with others is dropped, and the status line says so).
    ///
    /// On the add/edit form, a connection string (see [`conn_string::parse`])
    /// fills the engine, file, host, port, user, database and TLS-mode
    /// fields — and the name, when it is still empty — and its password is
    /// held in memory for the next connect, never saved.
    ///
    /// Returns `false` only for ordinary one-line text on a text field of the
    /// form, which the host then delivers as keystrokes; `true` means the
    /// paste has been dealt with.
    pub fn paste(&mut self, text: &str) -> bool {
        if self.held.is_some() || self.confirming() {
            return true;
        }
        if let Some(screen) = self.compare.as_ref().map(|c| c.screen) {
            if matches!(screen, Screen::Pick | Screen::Password | Screen::SavePath) {
                self.paste_line(text);
            }
            return true;
        }
        match self.view {
            View::Form => return self.paste_form(text),
            View::Password
            | View::SaveName
            | View::Params
            | View::Ask
            | View::Import
            | View::CellEdit
            | View::Export => self.paste_line(text),
            View::Workbench => self.paste_workbench(text),
            View::Connections
            | View::History
            | View::Saved
            | View::Confirm
            | View::Cell
            | View::Log
            | View::Erd => {}
        }
        true
    }

    /// Type `text` into the one-line input that has the focus.
    fn paste_line(&mut self, text: &str) {
        let line = text.trim_end_matches(['\r', '\n']);
        if line.chars().any(char::is_control) {
            self.message = Some(t!("msg.db_paste_dropped").to_string());
            return;
        }
        for c in line.chars() {
            let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
            self.handle_key(key, Pages::default());
        }
    }

    /// A paste in the workbench: into the editor as text, or into the filter
    /// being typed.
    fn paste_workbench(&mut self, text: &str) {
        if self.query_running() || self.pending_reconnect.is_some() {
            return;
        }
        let filtering = self.row_filter.open
            || match self.focus {
                Pane::Tree => self.tree.filtering,
                Pane::Results => self.grid.filtering,
                Pane::Editor => false,
            };
        if filtering {
            self.paste_line(text);
        } else if self.focus == Pane::Editor {
            let text: String = text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .chars()
                .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
                .collect();
            self.query.insert_text(&text);
            self.popup = None;
            self.message = None;
        }
    }

    /// A paste on the add/edit form (see [`Self::paste`]).
    fn paste_form(&mut self, text: &str) -> bool {
        match conn_string::parse(text) {
            Ok(parsed) => {
                self.fill_form(parsed);
                true
            }
            Err(conn_string::ParseError::NotAConnectionString) => {
                // A toggle row reads a space as "switch".
                let field = self.form.sel < FORM_FIELDS && self.form.sel != FORM_KIND;
                if field && !text.chars().any(char::is_control) {
                    return false;
                }
                if field {
                    self.paste_line(text);
                }
                true
            }
            Err(e) => {
                self.message = Some(t!("msg.db_dsn_invalid", error = e.to_string()).to_string());
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hold::Question;
    use crate::test_support::{file_workbench, press, preview};
    use crate::{Browser, Pane, View, editor};
    use vix_input::KeyCode;

    const DDL: &[&str] = &[
        "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)",
        "INSERT INTO t VALUES (1, 'a'), (2, 'b')",
    ];

    #[test]
    fn a_paste_cannot_answer_a_question() {
        let (mut b, dir) = file_workbench("paste-question", true, DDL);
        b.begin_tx();
        b.request_disconnect();
        assert!(matches!(
            b.question(),
            Some(Question::OpenTransaction { .. })
        ));
        assert!(b.paste("count"), "taken, so the host does not type it");
        assert!(matches!(
            b.question(),
            Some(Question::OpenTransaction { .. })
        ));
        press(&mut b, KeyCode::Esc);
        b.rollback_tx();
        preview(&mut b, "t");
        press(&mut b, KeyCode::Char('d'));
        b.request_disconnect();
        assert_eq!(b.question(), Some(Question::DiscardStaged));
        assert!(b.paste("y"));
        assert!(b.has_staged_changes());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_paste_runs_no_command_in_a_list_or_the_grid() {
        let (mut b, dir) = file_workbench("paste-lists", true, DDL);
        preview(&mut b, "t");
        assert!(b.paste("d"));
        assert!(!b.has_staged_changes());
        b.history.push("select 1");
        b.open_history();
        assert!(b.paste("d"));
        assert_eq!(b.history.entries.len(), 1);
        b.view = View::Connections;
        assert!(b.paste("d"));
        assert_eq!(b.connections.len(), 1);
        b.view = View::Workbench;
        b.focus = Pane::Tree;
        assert!(b.paste("p"));
        assert_eq!(b.focus, Pane::Tree);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_paste_into_the_editor_is_text_only() {
        let (mut b, dir) = file_workbench("paste-editor", true, DDL);
        b.query = editor::Query::default();
        b.focus = Pane::Editor;
        assert!(b.paste("select\t1\r\nfrom t\u{1b};"));
        assert_eq!(b.query.text(), "select\t1\nfrom t;");
        assert_eq!(b.focus, Pane::Editor, "a tab does not move the focus");
        assert!(b.popup.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_paste_into_a_one_line_field_cannot_submit_it() {
        let (mut b, dir) = file_workbench("paste-line", true, DDL);
        b.open_run_file();
        assert!(b.paste("/tmp/x.sql\r\n"));
        assert_eq!(b.import_path, "/tmp/x.sql");
        assert_eq!(b.view, View::Import, "not submitted");
        assert!(b.paste("a\nb"));
        assert_eq!(b.import_path, "/tmp/x.sql");
        assert_eq!(b.message, Some(t!("msg.db_paste_dropped").to_string()));
        b.view = View::Workbench;
        b.focus = Pane::Tree;
        press(&mut b, KeyCode::Char('/'));
        assert!(b.paste("t\n"));
        assert_eq!(b.tree.filter, "t");
        assert!(b.tree.filtering);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_paste_on_the_form_changes_no_toggle() {
        let mut b = Browser::new(Vec::new());
        press(&mut b, KeyCode::Char('a'));
        b.form.sel = crate::FORM_WRITABLE;
        assert!(b.paste("a b"));
        assert!(!b.form.writable);
        b.form.sel = 0;
        assert!(!b.paste("name"), "typed into the field");
        assert!(b.paste("name\n"), "a line break would save the form");
        assert_eq!(b.view, View::Form);
    }
}
