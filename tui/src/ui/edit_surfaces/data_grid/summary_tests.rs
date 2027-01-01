//! The selection summary each of the three grids shows (T1180), drawn
//! through the whole app.

use ratatui::{Terminal, backend::TestBackend};

use super::test_support::shown;
use crate::app::App;
use crate::app::cov4::{app_at, temp};
use crate::app::edit_surface::EditSlot;

/// Draw the whole app and return its lines as shown.
fn screen(app: &mut App, w: u16, h: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::draw(app, f)).unwrap();
    shown(terminal.backend().buffer()).join("\n")
}

/// Every part of `needles` is on the screen.
fn assert_shows(screen: &str, needles: &[&str]) {
    for needle in needles {
        assert!(screen.contains(needle), "no {needle:?} in:\n{screen}");
    }
}

#[test]
fn the_table_editor_summarizes_the_selected_rows_of_the_cursor_column() {
    let mut app = app_at(&temp("t1180-table"));
    let mut grid = crate::edit_table::Grid::from_text("n,s\n1,a\n2,b\n,c\nx,d\n9,e\n", false);
    for row in 0..4 {
        grid.toggle_row(row);
    }
    app.edit.open_edit_table(grid);
    let s = screen(&mut app, 160, 20);
    assert_shows(
        &s,
        &[
            "sum 3",
            "avg 1.5",
            "min 1",
            "max 2",
            "count 3",
            "empty 1",
            "numbers 2",
        ],
    );
}

#[test]
fn column_view_summarizes_the_selected_rows_of_the_cursor_column() {
    let mut app = app_at(&temp("t1180-cv"));
    let text = "#+COLUMNS: %COST %ITEM\n* a\n:PROPERTIES:\n:COST: 0.1\n:END:\n* b\n:PROPERTIES:\n:COST: 0.2\n:END:\n";
    app.editor.new_tab_with_content(text);
    let mut view = crate::column_view::ColumnView::open(text, 0, (2025, 1, 2), None);
    view.toggle_all_rows();
    app.edit.open_column_view(view);
    let s = screen(&mut app, 160, 20);
    // Decimals add exactly: not 0.30000000000000004.
    assert_shows(
        &s,
        &["sum 0.3 ", "avg 0.15", "min 0.1", "max 0.2", "count 2"],
    );
}

#[cfg(feature = "sql")]
#[test]
fn the_results_grid_summarizes_the_selected_rows_with_staged_values() {
    let mut b = crate::db::Browser::new(Vec::new());
    b.view = crate::db::View::Workbench;
    b.grid.set(
        vec!["id".to_string()],
        vec![vec!["10".to_string()], vec!["20".to_string()]],
    );
    b.grid_view_mut().selection_mut().replace([0, 1]);
    let mut app = app_at(&temp("t1180-db"));
    app.db = Some(b);
    let s = screen(&mut app, 160, 30);
    assert_shows(&s, &["sum 30", "avg 15", "min 10", "max 20", "count 2"]);
    // A staged value is what the grid shows, so it is what is summed, also
    // after it is typed over (the same number of staged edits).
    for (value, sum) in [("22", "sum 42"), ("50", "sum 70")] {
        if let Some(b) = app.db.as_mut() {
            b.edits
                .insert((0, 0), ("10".to_string(), value.to_string()));
        }
        assert_shows(&screen(&mut app, 160, 30), &[sum]);
    }
}
