//! The File Information panel's writing statistics for an Org buffer
//! (T1017): prose words against `#+WORD_GOAL:`, characters and reading time,
//! the heading at point against its `WORD_GOAL` property, and the selection.

use crate::app::App;
use crate::file_information_panel::{Prose, Row, prose_rows};

impl App {
    /// The writing-statistics rows for the active tab, when it is Org.
    pub(in crate::app) fn org_prose_rows(&mut self) -> Vec<Row> {
        let Some(t) = self.active_org_tab_mut() else {
            return Vec::new();
        };
        let text = t.editor.get_content();
        let line = t.editor.cursor_line();
        let selected = t.editor.get_selection_text().filter(|s| !s.is_empty());
        let count = |part: &str, goal: Option<usize>| {
            let c = crate::org::prose_count(part);
            Prose {
                words: c.words,
                chars: c.chars,
                goal,
            }
        };
        let file = count(&text, crate::org::file_word_goal(&text));
        let lines: Vec<&str> = text.split('\n').collect();
        let heading = crate::org::governing_subtree(&text, line).map(|(start, end)| {
            let part = lines.get(start..end).unwrap_or_default().join("\n");
            count(&part, crate::org::heading_word_goal(&text, line))
        });
        let selection = selected.map(|s| count(&s, None));
        prose_rows(file, heading, selection)
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::settings::Settings;

    /// An Org buffer's panel rows count its prose against its goals.
    #[test]
    fn an_org_buffer_shows_its_prose_against_its_goals() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-prose-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("d.org"),
            "#+WORD_GOAL: 10\n* Chapter one\n:PROPERTIES:\n:WORD_GOAL: 4\n:END:\nthree more words\n",
        )
        .unwrap();
        let mut app =
            App::new(dir.clone(), Settings::default()).with_session_path(dir.join("s.toml"));
        app.open_initial(&dir.join("d.org"));
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(5);
        let rows = app.org_prose_rows();
        let values: Vec<&str> = rows.iter().map(|r| r.value.as_str()).collect();
        assert_eq!(rows.len(), 4, "{values:?}");
        assert!(
            values[0].contains('5') && values[0].contains("10"),
            "file: {values:?}"
        );
        assert!(
            values[3].contains('5') && values[3].contains('4'),
            "heading: {values:?}"
        );
        assert_eq!(values[2], "1 min");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
