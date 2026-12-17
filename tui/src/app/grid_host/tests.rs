//! The grids through the App (T1032 to T1034): synthetic mouse events and
//! keys, the context menu's two open paths and items, and widths kept
//! across a reload and a restart.

use ratatui::{Terminal, backend::TestBackend};
use vix_data_grid::GridControl;
use vix_input::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::app::App;
use crate::app::cov4::{app_at, temp};
use crate::app::edit_surface::EditSlot;

/// Draw the whole app and return its rows.
fn draw(app: &mut App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
    terminal.draw(|f| crate::ui::draw(app, f)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..buf.area.height)
        .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
        .collect()
}

/// Where `needle` is first drawn, as `(x, y)`.
fn find(rows: &[String], needle: &str) -> (u16, u16) {
    let (y, x) = rows
        .iter()
        .enumerate()
        .find_map(|(y, r)| r.find(needle).map(|i| (y, r[..i].chars().count())))
        .unwrap_or_else(|| panic!("{needle} not shown: {rows:#?}"));
    (u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
}

fn mouse(app: &mut App, kind: MouseEventKind, (x, y): (u16, u16), modifiers: KeyModifiers) {
    app.on_mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers,
    });
}

fn left(app: &mut App, at: (u16, u16), m: KeyModifiers) {
    mouse(app, MouseEventKind::Down(MouseButton::Left), at, m);
    mouse(app, MouseEventKind::Up(MouseButton::Left), at, m);
}

fn table_app(tag: &str) -> App {
    let mut app = app_at(&temp(tag));
    app.edit.open_edit_table(crate::edit_table::Grid::from_text(
        "name,n\nada,1\nbob,2\ncyd,3\ndee,4\n",
        false,
    ));
    app
}

fn selected(app: &App) -> usize {
    app.edit.edit_table().unwrap().selection_count().selected
}

#[test]
fn clicks_drags_shift_and_ctrl_select_rows_in_the_table_editor() {
    let mut app = table_app("t1032-mouse");
    let rows = draw(&mut app);
    left(&mut app, find(&rows, "bob"), KeyModifiers::NONE);
    assert_eq!(selected(&app), 1);
    assert_eq!(
        app.edit.edit_table().unwrap().row(),
        2,
        "the cursor moved there"
    );
    // A drag from ada to cyd selects the three.
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        find(&rows, "ada"),
        KeyModifiers::NONE,
    );
    mouse(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        find(&rows, "cyd"),
        KeyModifiers::NONE,
    );
    assert!(app.grid_drag_active());
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        find(&rows, "cyd"),
        KeyModifiers::NONE,
    );
    assert!(!app.grid_drag_active());
    assert_eq!(selected(&app), 3);
    left(&mut app, find(&rows, "dee"), KeyModifiers::SHIFT);
    assert_eq!(selected(&app), 4, "Shift+click extends from the anchor");
    left(&mut app, find(&rows, "bob"), KeyModifiers::CONTROL);
    assert_eq!(selected(&app), 3, "Ctrl+click removes one");
    // The keyboard has the same: Shift+Up extends.
    left(&mut app, find(&rows, "dee"), KeyModifiers::NONE);
    app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
    assert_eq!(selected(&app), 2);
    let rows = draw(&mut app);
    let note = t!("status.grid_selected", selected = 2, total = 4).to_string();
    assert!(rows.iter().any(|r| r.contains(&note)), "{note}: {rows:#?}");
}

#[test]
fn the_context_menu_opens_by_right_click_and_by_key_with_the_grid_items() {
    let mut app = table_app("t1033-menu");
    let rows = draw(&mut app);
    left(&mut app, find(&rows, "ada"), KeyModifiers::NONE);
    left(&mut app, find(&rows, "bob"), KeyModifiers::SHIFT);
    // A right-click on a selected row keeps the selection.
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Right),
        find(&rows, "bob"),
        KeyModifiers::NONE,
    );
    assert!(app.context_menu.is_some());
    assert_eq!(selected(&app), 2);
    let actions: Vec<&str> = app.context_entries().iter().map(|e| e.action).collect();
    assert!(actions.contains(&"grid.copy_csv") && actions.contains(&"grid.delete_rows"));
    let sql = app
        .context_entries()
        .iter()
        .find(|e| e.action == "grid.copy_sql_insert");
    assert_eq!(
        sql.and_then(|e| e.reason),
        Some("ui.grid_reason_results_only")
    );
    let menu = draw(&mut app);
    let label = format!(
        "{} ({})",
        t!("menu.item.grid.copy_sql_insert"),
        t!("ui.grid_reason_results_only")
    );
    assert!(
        menu.iter().any(|r| r.contains(&label)),
        "disabled with its reason: {menu:#?}"
    );
    // Enter on a disabled item says why and runs nothing.
    for _ in 0..3 {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.context_menu.is_none());
    assert_eq!(app.status, t!("ui.grid_reason_results_only").to_string());
    // On an unselected row it selects only that row first.
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Right),
        find(&rows, "dee"),
        KeyModifiers::NONE,
    );
    assert_eq!(selected(&app), 1);
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    // Shift+F10 and the Menu key open it at the cursor's row.
    app.on_key(KeyEvent::new(KeyCode::F(10), KeyModifiers::SHIFT));
    let cm = app.context_menu.as_ref().expect("Shift+F10 opens it");
    assert_eq!(cm.y, find(&rows, "dee").1, "at the cursor's row");
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.on_key(KeyEvent::new(KeyCode::Menu, KeyModifiers::NONE));
    assert!(app.context_menu.is_some(), "the Menu key opens it");
    // The first item, Copy, copies the selected row.
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        app.status,
        t!("status.grid_copied_rows", count = 1).to_string()
    );
    app.run_action("grid.context_menu");
    assert!(app.context_menu.is_some(), "and the action id");
}

#[test]
fn every_grid_item_is_an_action_with_one_undo_step_in_the_table_editor() {
    let mut app = table_app("t1033-items");
    let rows = draw(&mut app);
    left(&mut app, find(&rows, "ada"), KeyModifiers::NONE);
    left(&mut app, find(&rows, "bob"), KeyModifiers::SHIFT);
    for (id, note) in [
        ("grid.copy_tsv", t!("status.grid_copied_rows", count = 2)),
        ("grid.copy_csv", t!("status.grid_copied_rows", count = 2)),
        ("grid.copy_json", t!("status.grid_copied_rows", count = 2)),
        ("grid.copy_sql_insert", t!("ui.grid_reason_results_only")),
    ] {
        app.run_action(id);
        assert_eq!(app.status, note.to_string(), "{id}");
    }
    let tabs = app.editor.tabs.len();
    app.run_action("grid.export_rows_tab");
    assert_eq!(app.editor.tabs.len(), tabs + 1, "a new tab");
    let export = app.editor.tabs.last().unwrap().text();
    assert_eq!(export, "name,n\nada,1\nbob,2\n");
    app.run_action("grid.duplicate_rows");
    let grid = app.edit.edit_table().unwrap();
    assert_eq!(
        grid.to_text(),
        "name,n\nada,1\nada,1\nbob,2\nbob,2\ncyd,3\ndee,4\n"
    );
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE));
    app.run_action("grid.select_all");
    assert_eq!(selected(&app), 4);
    app.run_action("grid.delete_rows");
    assert_eq!(app.edit.edit_table().unwrap().to_text(), "name,n\n");
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE));
    assert_eq!(
        app.edit.edit_table().unwrap().to_text(),
        "name,n\nada,1\nbob,2\ncyd,3\ndee,4\n",
        "each item is one undo step"
    );
    app.run_action("grid.select_all");
    app.run_action("grid.clear_selection");
    assert_eq!(selected(&app), 0);
    app.edit.close_edit_table();
    app.run_action("grid.copy_csv");
    assert_eq!(app.status, t!("status.grid_none_open").to_string());
}

#[test]
fn header_clicks_sort_and_widths_set_by_hand_survive_a_reload_and_a_restart() {
    let root = temp("t1034-widths");
    let file = root.join("people.csv");
    std::fs::write(&file, "name,n\nbob,2\nada,1\n").unwrap();
    let mut app = app_at(&root);
    app.open_initial(&file);
    app.run_action("tools.edit_table");
    let rows = draw(&mut app);
    left(&mut app, find(&rows, "name"), KeyModifiers::NONE);
    let rows = draw(&mut app);
    assert!(rows.iter().any(|r| r.contains("\u{25b2}name")), "{rows:#?}");
    assert_eq!(app.edit.edit_table().unwrap().cell(1, 0), "ada");
    // Drag the border after "name" to 12 wide.
    app.sync_grid_widths();
    let (x, y) = find(&rows, "\u{25b2}name");
    let border = x + u16::try_from(app.edit.edit_table().unwrap().view().widths()[0]).unwrap();
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (border, y),
        KeyModifiers::NONE,
    );
    mouse(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        (x + 12, y),
        KeyModifiers::NONE,
    );
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x + 12, y),
        KeyModifiers::NONE,
    );
    draw(&mut app);
    assert_eq!(app.edit.edit_table().unwrap().view().widths()[0], 12);
    app.sync_grid_widths();
    // Close and open the same file again: the width is kept.
    app.edit.close_edit_table();
    app.sync_grid_widths();
    app.run_action("tools.edit_table");
    app.sync_grid_widths();
    draw(&mut app);
    assert_eq!(app.edit.edit_table().unwrap().view().widths()[0], 12);
    app.save_session().unwrap();
    // And after a restart.
    let mut again = app_at(&root);
    again.open_initial(&file);
    again.run_action("tools.edit_table");
    again.sync_grid_widths();
    draw(&mut again);
    assert_eq!(again.edit.edit_table().unwrap().view().widths()[0], 12);
    assert!(
        again
            .edit
            .edit_table_mut()
            .unwrap()
            .view_mut()
            .anchor()
            .is_none()
    );
}
