//! The Table Editor over the shared grid view (T1029): a 10,000-row table
//! draws only its visible rows, follows the cursor to the end and back, and
//! bumps its revision on every edit.

use std::fmt::Write as _;
use vix_data_grid::{Buffer, GridSource, Look, Rect};
use vix_edit_table::Grid;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn key(g: &mut Grid, code: KeyCode) {
    g.handle_key(KeyEvent::new(code, KeyModifiers::NONE), 10);
}

/// Draw a frame and return its lines.
fn draw(g: &mut Grid) -> Vec<String> {
    let area = Rect::new(0, 0, 60, 12);
    let mut buf = Buffer::empty(area);
    g.draw(&Look::default(), area, &mut buf);
    (0..area.height)
        .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect())
        .collect()
}

#[test]
fn ten_thousand_rows_draw_only_the_visible_window() {
    let mut csv = String::from("id,name\n");
    for r in 0..10_000 {
        writeln!(csv, "{r},row {r}").unwrap();
    }
    let mut g = Grid::from_text(&csv, false);
    assert_eq!(GridSource::row_count(&g), 10_000);
    let lines = draw(&mut g);
    // The checkbox column comes first (T1031).
    assert!(lines[0].starts_with("[ ] id "), "{lines:?}");
    assert!(lines[1].starts_with("[ ] 0 "), "{lines:?}");
    assert_eq!(g.view().visible_rows(), 0..11);
    // To the last row: the window is the last eleven rows.
    key(&mut g, KeyCode::Char('G'));
    let lines = draw(&mut g);
    assert_eq!(g.view().visible_rows(), 9_989..10_000);
    assert!(lines[11].starts_with("[ ] 9999 "), "{lines:?}");
    assert_eq!(g.row_scroll(), 9_990, "counted with the header as row 0");
    // Back to the top.
    key(&mut g, KeyCode::Char('g'));
    key(&mut g, KeyCode::Down);
    draw(&mut g);
    assert_eq!(g.view().visible_rows(), 0..11);
}

#[test]
fn every_edit_is_a_new_revision() {
    let mut g = Grid::from_text("a,b\n1,2\n", false);
    let start = g.revision();
    key(&mut g, KeyCode::Down);
    assert_eq!(g.revision(), start, "moving changes nothing");
    key(&mut g, KeyCode::Delete);
    assert_ne!(g.revision(), start, "clearing a cell does");
    let cleared = g.revision();
    key(&mut g, KeyCode::Char('u'));
    assert_ne!(g.revision(), cleared, "undo does");
}
