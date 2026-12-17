//! A headline's TODO keyword and priority, stepped from the Org menu:
//! Priority Up/Down, and Org → TODO Keywords (T1010), which step the keyword
//! through the file's `#+TODO` sets as Org's `S-` and `C-S-` arrows do,
//! repeating and logging like Cycle TODO.

use super::App;

impl App {
    /// Move the headline at the cursor's `[#X]` priority cookie one step
    /// toward `highest` (`up`) or `lowest`, using the
    /// `org_priority_highest`/`_lowest`/`_default` settings
    /// (`org.priority.up` / `org.priority.down`).
    pub(super) fn org_priority(&mut self, up: bool) {
        let highest = self.settings.org_priority_highest;
        let lowest = self.settings.org_priority_lowest;
        let default = self.settings.org_priority_default;
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        let line = tab.editor.cursor_line();
        let text = tab.editor.get_content();
        let result = if up {
            crate::org::priority_up(&text, line, highest, lowest, default)
        } else {
            crate::org::priority_down(&text, line, highest, lowest, default)
        };
        if let Some(new) = result {
            tab.editor.set_content(&new);
            tab.editor.set_cursor_line(line);
            tab.dirty = true;
        } else {
            self.status = t!("status.org_not_headline").to_string();
        }
    }

    /// Step the keyword of the headline at the cursor for `action`
    /// (`org.todo.next`/`.previous`/`.next_set`/`.previous_set`).
    pub(super) fn org_todo_step(&mut self, action: &str) {
        let step: fn(&str, usize) -> Option<String> = match action {
            "org.todo.next" => |t, l| crate::org::shift_todo_at(t, l, &App::org_timestamp(), true),
            "org.todo.previous" => {
                |t, l| crate::org::shift_todo_at(t, l, &App::org_timestamp(), false)
            }
            "org.todo.next_set" => {
                |t, l| crate::org::switch_todo_set_at(t, l, &App::org_timestamp(), true)
            }
            _ => |t, l| crate::org::switch_todo_set_at(t, l, &App::org_timestamp(), false),
        };
        self.org_rewrite_line(step);
        self.org_refresh_statistics();
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::settings::Settings;

    /// The four steps through a file's two keyword sets, from the menu.
    #[test]
    fn the_keyword_steps_follow_the_files_sets() {
        let doc = "#+TODO: TODO NEXT | DONE\n#+TODO: BUG | FIXED\n* NEXT Task\n";
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-org-todo-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app =
            App::new(dir.clone(), Settings::default()).with_session_path(dir.join("s.toml"));
        app.editor.new_tab_with_content(doc);
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(2);
        let line = |app: &App| {
            app.editor
                .active_tab()
                .unwrap()
                .text()
                .lines()
                .nth(2)
                .unwrap()
                .to_string()
        };
        app.run_action("org.todo.next");
        assert_eq!(line(&app), "* DONE Task");
        app.run_action("org.todo.next");
        assert_eq!(
            line(&app),
            "* BUG Task",
            "S-Right crosses into the next set"
        );
        app.run_action("org.todo.previous_set");
        assert_eq!(line(&app), "* TODO Task");
        app.run_action("org.todo.next_set");
        assert_eq!(line(&app), "* BUG Task");
        app.run_action("org.todo.previous");
        assert_eq!(line(&app), "* DONE Task");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
