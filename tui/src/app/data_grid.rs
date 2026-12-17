//! The App side of the shared grids (`vix-data-grid`, T1030, T1031): the
//! Table Editor's keys, and the text a grid copied and the note it left for
//! the status line. Clicks, drags and the context menu are in `grid_host`.

use vix_input::KeyEvent;

use super::App;
use super::edit_surface::EditSlot;
use crate::geo::Geo;

impl App {
    /// Route a key to the open table editor and act on its outcome, its
    /// copied text and its status note.
    pub(super) fn edit_table_key(&mut self, key: KeyEvent) {
        if self.grid_menu_key(&key) {
            return;
        }
        let page = usize::from(self.layout.edit_table.height).minus(1).max(1);
        let (outcome, notes) = match self.edit.edit_table_mut() {
            Some(grid) => (
                grid.handle_key(key, page),
                (grid.take_status(), grid.take_copy()),
            ),
            None => return,
        };
        self.grid_notes(notes);
        match outcome {
            crate::edit_table::Outcome::Close => self.edit.close_edit_table(),
            crate::edit_table::Outcome::Save => self.save_edit_table(),
            crate::edit_table::Outcome::Consumed => {}
        }
    }

    /// Show a grid's status note and put the text it copied on the
    /// clipboard (through the editor's fallback-aware copy when a buffer is
    /// open, so something is always stored).
    pub(super) fn grid_notes(&mut self, (status, copied): (Option<String>, Option<String>)) {
        if let Some(text) = copied {
            if let Some(tab) = self.editor.active_tab_mut() {
                tab.editor.copy_to_clipboard(&text);
            } else if crate::clipboard::set(&text).is_err() {
                self.messages
                    .warn(t!("msg.large_file_copy_failed").to_string());
            }
        }
        if let Some(msg) = status {
            self.status = msg;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use ratatui::{Terminal, backend::TestBackend};
    use vix_input::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    /// Draw the whole app and return its rows.
    fn draw(app: &mut App) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
        terminal.draw(|f| crate::ui::draw(app, f)).unwrap();
        let buf = terminal.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    /// Click the first cell showing `needle`.
    fn click(app: &mut App, rows: &[String], needle: &str) {
        let (y, x) = rows
            .iter()
            .enumerate()
            .find_map(|(y, r)| r.find(needle).map(|i| (y, r[..i].chars().count())))
            .unwrap_or_else(|| panic!("{needle} not shown: {rows:#?}"));
        app.on_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: u16::try_from(x).unwrap(),
            row: u16::try_from(y).unwrap(),
            modifiers: KeyModifiers::NONE,
        });
    }

    #[test]
    fn clicking_the_table_editor_boxes_selects_and_the_status_line_counts() {
        let mut app = app_at(&temp("t1031-table"));
        app.edit.open_edit_table(crate::edit_table::Grid::from_text(
            "h1,h2\na,1\nb,2\nc,3\n",
            false,
        ));
        let rows = draw(&mut app);
        assert!(rows.iter().any(|r| r.contains("[ ] h1")), "{rows:#?}");
        click(&mut app, &rows, "[ ] b");
        let rows = draw(&mut app);
        assert!(rows.iter().any(|r| r.contains("[x] b")), "{rows:#?}");
        assert!(
            rows.iter().any(|r| r.contains("[-] h1")),
            "partial: {rows:#?}"
        );
        let note = t!("status.grid_selected", selected = 1, total = 3).to_string();
        assert!(rows.iter().any(|r| r.contains(&note)), "{note}: {rows:#?}");
        click(&mut app, &rows, "[-] h1");
        let rows = draw(&mut app);
        assert!(rows.iter().any(|r| r.contains("[x] h1")), "all: {rows:#?}");
        click(&mut app, &rows, "[x] h1");
        let rows = draw(&mut app);
        assert!(
            rows.iter().any(|r| r.contains("[ ] h1")),
            "cleared: {rows:#?}"
        );
        // A copy reaches the clipboard and the status line.
        app.edit_table_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        assert_eq!(app.status, t!("status.grid_copied_cell").to_string());
    }
}
