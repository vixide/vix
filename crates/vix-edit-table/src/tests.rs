use super::*;

fn key(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn code(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn grid() -> Grid {
    Grid::from_text("a,b,c\n1,2,3\n4,5,6\n", false)
}

#[test]
fn parses_into_a_rectangle() {
    let g = Grid::from_text("a,b,c\n1,2\n", false);
    assert_eq!(g.row_count(), 2);
    assert_eq!(g.col_count(), 3);
    assert_eq!(g.cell(1, 2), "", "short row is padded");
}

#[test]
fn empty_input_has_one_cell() {
    let g = Grid::from_text("", false);
    assert_eq!(g.row_count(), 1);
    assert_eq!(g.col_count(), 1);
}

#[test]
fn navigation_moves_and_clamps() {
    let mut g = grid();
    assert_eq!((g.row(), g.col()), (0, 0));
    g.handle_key(code(KeyCode::Up), 1);
    assert_eq!(g.row(), 0, "up at top stays");
    g.handle_key(code(KeyCode::Down), 1);
    g.handle_key(key('l'), 1);
    assert_eq!((g.row(), g.col()), (1, 1));
    g.handle_key(code(KeyCode::End), 1);
    assert_eq!(g.col(), 2);
    g.handle_key(key('G'), 1);
    assert_eq!(g.row(), 2);
    g.handle_key(code(KeyCode::Down), 1);
    assert_eq!(g.row(), 2, "down at bottom stays");
}

#[test]
fn edits_a_cell() {
    let mut g = grid();
    g.handle_key(code(KeyCode::Down), 1); // row 1
    g.handle_key(code(KeyCode::Enter), 1); // begin edit
    assert!(g.is_editing());
    assert_eq!(g.edit_buffer(), "1", "seeded with current value");
    g.handle_key(code(KeyCode::Backspace), 1);
    g.handle_key(key('9'), 1);
    g.handle_key(code(KeyCode::Enter), 1); // commit, move down
    assert!(!g.is_editing());
    assert_eq!(g.cell(1, 0), "9");
    assert!(g.is_dirty());
    assert_eq!(g.row(), 2, "Enter commits and moves down");
}

#[test]
fn escape_cancels_an_edit() {
    let mut g = grid();
    g.handle_key(code(KeyCode::Enter), 1);
    g.handle_key(key('z'), 1);
    g.handle_key(code(KeyCode::Esc), 1);
    assert_eq!(g.cell(0, 0), "a", "cell unchanged");
    assert!(!g.is_dirty());
}

#[test]
fn inserts_and_deletes_rows() {
    let mut g = grid();
    let before = g.row_count();
    g.handle_key(alt(KeyCode::Down), 1); // insert row below
    assert_eq!(g.row_count(), before + 1);
    g.handle_key(alt(KeyCode::Delete), 1); // delete it
    assert_eq!(g.row_count(), before);
}

#[test]
fn inserts_and_deletes_columns() {
    let mut g = grid();
    let before = g.col_count();
    g.handle_key(alt(KeyCode::Right), 1);
    assert_eq!(g.col_count(), before + 1);
    g.handle_key(alt(KeyCode::Backspace), 1);
    assert_eq!(g.col_count(), before);
}

#[test]
fn keeps_at_least_one_row_and_column() {
    let mut g = Grid::from_text("x", false);
    g.handle_key(alt(KeyCode::Delete), 1);
    g.handle_key(alt(KeyCode::Backspace), 1);
    assert_eq!(g.row_count(), 1);
    assert_eq!(g.col_count(), 1);
}

#[test]
fn sorts_by_column_keeping_header() {
    let mut g = Grid::from_text("n\n3\n1\n2\n", false);
    g.handle_key(key('s'), 1); // ascending
    assert_eq!(g.cell(0, 0), "n", "header stays first");
    assert_eq!(g.cell(1, 0), "1");
    assert_eq!(g.cell(3, 0), "3");
    g.handle_key(key('s'), 1); // descending
    assert_eq!(g.cell(1, 0), "3");
    assert_eq!(g.to_text(), "n\n3\n2\n1\n", "saving writes the order shown");
    g.handle_key(key('s'), 1); // off
    assert_eq!(g.cell(1, 0), "3");
    assert_eq!(g.cell(2, 0), "1", "the stored order is back");
    assert_eq!(g.to_text(), "n\n3\n1\n2\n");
}

#[test]
fn sort_is_numeric_when_possible() {
    let mut g = Grid::from_text("n\n10\n9\n", false);
    g.handle_key(key('s'), 1);
    assert_eq!(g.cell(1, 0), "9", "9 < 10 numerically, not lexically");
}

#[test]
fn filters_rows_and_finds_cells() {
    let mut g = Grid::from_text("a,b\n15,x\n2,y\n5,z5\n", false);
    g.handle_key(key('/'), 1);
    assert!(g.is_finding());
    g.handle_key(key('5'), 1);
    assert_eq!(g.row_count(), 3, "header and the two rows holding 5");
    g.handle_key(code(KeyCode::Enter), 1);
    assert_eq!(g.find_buffer(), "5");
    g.handle_key(key('n'), 1);
    assert_eq!((g.row(), g.col()), (1, 0), "15");
    g.handle_key(key('n'), 1);
    assert_eq!((g.row(), g.col()), (2, 0), "5");
    g.handle_key(key('n'), 1);
    assert_eq!((g.row(), g.col()), (2, 1), "z5");
    g.handle_key(key('N'), 1);
    assert_eq!((g.row(), g.col()), (2, 0));
    assert_eq!(
        g.to_text(),
        "a,b\n15,x\n2,y\n5,z5\n",
        "a filter drops nothing"
    );
    g.handle_key(key('/'), 1);
    g.handle_key(key('q'), 1);
    g.handle_key(code(KeyCode::Enter), 1);
    g.handle_key(key('n'), 1);
    assert!(g.take_status().is_some(), "not found is said");
    g.handle_key(key('/'), 1);
    g.handle_key(code(KeyCode::Esc), 1);
    assert_eq!(g.row_count(), 4, "Esc clears the filter");
    g.handle_key(key('n'), 1);
    assert!(g.take_status().is_some(), "no query is said");
}

#[test]
fn undo_and_redo_round_trip() {
    let mut g = grid();
    g.handle_key(code(KeyCode::Enter), 1);
    g.handle_key(key('Z'), 1);
    g.handle_key(code(KeyCode::Enter), 1); // commit -> cell becomes "aZ"? seeded "a"+"Z"
    assert_eq!(g.cell(0, 0), "aZ");
    g.handle_key(key('u'), 1);
    assert_eq!(g.cell(0, 0), "a", "undo restores");
    g.handle_key(ctrl('r'), 1);
    assert_eq!(g.cell(0, 0), "aZ", "redo reapplies");
}

#[test]
fn round_trips_to_text() {
    let g = grid();
    assert_eq!(g.to_text(), "a,b,c\n1,2,3\n4,5,6\n");
}

#[test]
fn save_and_close_outcomes() {
    let mut g = grid();
    assert_eq!(g.handle_key(ctrl('s'), 1), Outcome::Save);
    assert_eq!(g.handle_key(key('q'), 1), Outcome::Close);
    assert_eq!(g.handle_key(code(KeyCode::Esc), 1), Outcome::Close);
    // Esc while editing cancels rather than closing.
    g.handle_key(code(KeyCode::Enter), 1);
    assert_eq!(g.handle_key(code(KeyCode::Esc), 1), Outcome::Consumed);
}

#[test]
fn vertical_scroll_pins_the_header_and_follows_the_cursor() {
    let mut g = Grid::from_text("h\n1\n2\n3\n4\n5\n6\n", false);
    // Header selected: body starts at the first data row.
    g.ensure_row_visible(3);
    assert_eq!(g.row_scroll(), 1, "body never shows row 0 (pinned header)");
    // Move to the last row; the window follows but stays >= 1.
    g.handle_key(key('G'), 3);
    g.ensure_row_visible(3);
    assert!(g.row_scroll() >= 1);
    assert!(g.row() < g.row_scroll() + 3 && g.row() >= g.row_scroll());
}

#[test]
fn tsv_round_trips_with_tabs() {
    let g = Grid::from_text("a\tb\n1\t2\n", true);
    assert_eq!(g.col_count(), 2);
    assert_eq!(g.to_text(), "a\tb\n1\t2\n");
}

#[test]
fn every_shared_key_works_in_the_table_editor() {
    use vix_data_grid::{GridCommand, KEYS};
    for row in KEYS {
        for binding in row.keys {
            let mut g = Grid::from_text("h1,h2,h3\n3,b,x\n1,a,y\n2,c,x\n", false);
            g.handle_key(code(KeyCode::Down), 1);
            g.handle_key(code(KeyCode::Right), 1);
            let before = (g.row(), g.col());
            assert_eq!(g.handle_key(binding.event(), 1), Outcome::Consumed);
            let at = (g.row(), g.col());
            let token = binding.token();
            match row.command {
                GridCommand::Up | GridCommand::PageUp | GridCommand::FirstRow => {
                    assert_eq!(at, (0, 1), "{token}");
                }
                GridCommand::Down | GridCommand::PageDown => assert_eq!(at, (2, 1), "{token}"),
                GridCommand::Left | GridCommand::FirstColumn => assert_eq!(at, (1, 0), "{token}"),
                GridCommand::Right | GridCommand::LastColumn => assert_eq!(at, (1, 2), "{token}"),
                GridCommand::LastRow => assert_eq!(at, (3, 1), "{token}"),
                GridCommand::Sort => {
                    assert_eq!(g.cell(1, 1), "a", "{token}");
                    assert_eq!(g.cell(g.row(), 0), "3", "the cursor's row moved with it");
                    assert_eq!(g.row(), 2, "{token}");
                }
                GridCommand::Filter => assert!(g.is_finding(), "{token}"),
                GridCommand::FindNext | GridCommand::FindPrevious => {
                    assert_eq!(at, before, "{token}");
                    assert!(g.take_status().is_some(), "{token}: no query is said");
                }
                GridCommand::Widen => assert_eq!(g.view().width_adjustment(1), 1, "{token}"),
                GridCommand::Narrow => assert_eq!(g.view().width_adjustment(1), -1, "{token}"),
                GridCommand::CopyCell => assert_eq!(g.take_copy().as_deref(), Some("b"), "{token}"),
                GridCommand::CopyRows => {
                    assert_eq!(g.take_copy().as_deref(), Some("3\tb\tx"), "{token}");
                }
                GridCommand::ToggleRow => assert_eq!(g.selection_count().selected, 1, "{token}"),
                GridCommand::ToggleAll => assert_eq!(g.selection_count().selected, 3, "{token}"),
                GridCommand::ExtendUp | GridCommand::ExtendPageUp => {
                    assert_eq!(at, (0, 1), "{token}: onto the header, nothing to extend");
                    assert_eq!(g.selection_count().selected, 0, "{token}");
                }
                GridCommand::ExtendDown | GridCommand::ExtendPageDown => {
                    assert_eq!(at, (2, 1), "{token}");
                    assert_eq!(g.selection_count().selected, 2, "{token}");
                }
                GridCommand::AddSort => assert_eq!(g.cell(1, 1), "a", "{token}"),
                GridCommand::FitColumn => {
                    assert_eq!(g.view().hand_widths().get(1), Some(&Some(3)), "{token}");
                }
                GridCommand::ContextMenu => assert_eq!(at, before, "{token}: the host's"),
                other => panic!("{other:?} is not tested"),
            }
        }
    }
}

#[test]
fn the_selection_follows_its_rows_through_sort_filter_insert_and_delete() {
    let mut g = Grid::from_text("n,w\n3,c\n1,a\n2,b\n", false);
    g.handle_key(code(KeyCode::Down), 1); // the row 3,c
    g.handle_key(key(' '), 1);
    assert_eq!(g.selection_count().selected, 1);
    // Sort ascending: 3,c moves to the bottom and stays selected.
    g.handle_key(key('s'), 1);
    assert_eq!(g.cell(3, 0), "3");
    assert_eq!(g.row(), 3, "the cursor followed the row");
    let count = g.selection_count();
    assert_eq!((count.selected, count.visible, count.hidden), (1, 3, 0));
    // A filter hiding it keeps it selected, counted apart.
    g.handle_key(key('/'), 1);
    g.handle_key(key('a'), 1);
    g.handle_key(code(KeyCode::Enter), 1);
    let count = g.selection_count();
    assert_eq!((count.selected, count.visible, count.hidden), (0, 1, 1));
    // Select-all over the filter adds 1,a only.
    g.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL), 1);
    let count = g.selection_count();
    assert_eq!((count.selected, count.visible, count.hidden), (1, 1, 1));
    // An insert clears the filter and the new row is not selected.
    g.handle_key(alt(KeyCode::Down), 1);
    let count = g.selection_count();
    assert_eq!((count.selected, count.visible, count.hidden), (2, 4, 0));
    // Copy the selected rows in the order shown.
    g.handle_key(key('Y'), 1);
    assert_eq!(g.take_copy().as_deref(), Some("1\ta\n3\tc"));
    // Deleting a selected row drops it from the selection.
    g.handle_key(key('g'), 1);
    g.handle_key(code(KeyCode::Down), 1);
    assert_eq!(g.cell(g.row(), 0), "1");
    g.handle_key(alt(KeyCode::Delete), 1);
    assert_eq!(g.selection_count().selected, 1);
    // Undo brings the row back; the selection keeps what it has.
    g.handle_key(key('u'), 1);
    assert_eq!(g.row_count(), 5);
    // Space on the header selects every shown row, again clears them.
    g.handle_key(key('g'), 1);
    g.handle_key(key(' '), 1);
    assert_eq!(g.selection_count().selected, 4);
    g.toggle_all_rows();
    assert_eq!(g.selection_count().selected, 0);
    g.toggle_row(0);
    assert_eq!(g.selection_count().selected, 1);
}

#[test]
fn delete_and_duplicate_act_on_the_selection_as_one_undo_step_each() {
    use vix_data_grid::{GridAction, GridControl, run};
    let mut g = Grid::from_text(
        "n
1
2
3
4
",
        false,
    );
    g.handle_key(code(KeyCode::Down), 1);
    g.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT), 1);
    assert_eq!(g.selection_count().selected, 2, "Shift+Down extends");
    assert_eq!(
        g.action_rows(),
        vec![vec!["1".to_string()], vec!["2".to_string()]]
    );
    run(&mut g, GridAction::DuplicateRows).unwrap();
    assert_eq!(
        g.to_text(),
        "n
1
1
2
2
3
4
"
    );
    assert_eq!(g.selection_count().selected, 2, "the copies are selected");
    g.handle_key(key('u'), 1);
    assert_eq!(
        g.to_text(),
        "n
1
2
3
4
",
        "one undo step"
    );
    g.view_mut().selection_mut().clear();
    g.set_cursor_row(2);
    run(&mut g, GridAction::DeleteRows).unwrap();
    assert_eq!(
        g.to_text(),
        "n
1
2
4
",
        "the cursor's row with none selected"
    );
    run(&mut g, GridAction::SelectAll).unwrap();
    run(&mut g, GridAction::DeleteRows).unwrap();
    assert_eq!(
        g.to_text(),
        "n
"
    );
    g.handle_key(key('u'), 1);
    assert_eq!(
        g.to_text(),
        "n
1
2
4
",
        "one undo step"
    );
    assert_eq!(
        vix_data_grid::refusal(&g, GridAction::CopySqlInsert),
        Some("ui.grid_reason_results_only")
    );
}

#[test]
fn header_clicks_sort_by_several_keys_numbered_in_the_header() {
    use vix_data_grid::GridControl;
    let mut g = Grid::from_text(
        "a,b
2,x
1,y
1,x
",
        false,
    );
    assert_eq!(g.sort_by(0, false), None);
    assert_eq!(g.sort_by(1, true), None);
    assert_eq!(
        g.to_text(),
        "a,b
1,x
1,y
2,x
"
    );
    g.handle_key(key('S'), 1); // the cursor's column, b, turns descending
    assert_eq!(
        g.to_text(),
        "a,b
1,y
1,x
2,x
"
    );
    let area = vix_data_grid::Rect::new(0, 0, 30, 5);
    let mut buf = vix_data_grid::Buffer::empty(area);
    g.draw(&vix_data_grid::Look::default(), area, &mut buf);
    let header: String = (0..30).map(|x| buf[(x, 0)].symbol().to_string()).collect();
    assert!(header.contains("▲1a") && header.contains("▼2b"), "{header}");
}

#[test]
fn the_selection_summary_follows_edits_undo_and_the_cursor_column() {
    let mut g = grid();
    assert_eq!(g.selection_summary(), None, "nothing selected");
    g.toggle_row(0);
    g.toggle_row(1);
    let sum = |g: &mut Grid| g.selection_summary().and_then(|s| s.sum);
    assert_eq!(sum(&mut g).as_deref(), Some("5"), "column a: 1 + 4");
    // Edit the first data cell from 1 to 12.
    for k in [
        code(KeyCode::Down),
        code(KeyCode::Enter),
        key('2'),
        code(KeyCode::Enter),
    ] {
        g.handle_key(k, 1);
    }
    assert_eq!(sum(&mut g).as_deref(), Some("16"));
    g.handle_key(key('u'), 1);
    assert_eq!(sum(&mut g).as_deref(), Some("5"));
    g.handle_key(code(KeyCode::Right), 1);
    assert_eq!(sum(&mut g).as_deref(), Some("7"), "column b: 2 + 5");
}
