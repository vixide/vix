//! Tests of the parent module, kept in a file of their own (T995).

use super::*;
use crate::test_support::{ctrl, family, press, preview, select_table, typed, workbench};
use crate::{Pages, connect};

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-panels-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// T925: a list opened with no connection has no workbench behind it,
/// so one Esc (or q) closes the browser.
#[test]
fn leaving_a_list_opened_without_a_connection_closes_the_browser() {
    for leave in [KeyCode::Esc, KeyCode::Char('q')] {
        for open in [Browser::open_history, Browser::open_saved] {
            let mut b = Browser::new(Vec::new());
            open(&mut b);
            let out = b.handle_key(crate::test_support::key(leave), Pages::default());
            assert_eq!(out, Outcome::Close);
        }
    }
}

#[test]
fn the_history_list_navigates_inserts_and_deletes() {
    let mut b = family(false);
    for sql in ["SELECT 1", "SELECT 2", "SELECT 3"] {
        b.history.push(sql);
    }
    ctrl(&mut b, 'r');
    assert_eq!(b.view, View::History);
    let newest = b.history.entries[0].clone();
    press(&mut b, KeyCode::Down);
    press(&mut b, KeyCode::Char('j'));
    press(&mut b, KeyCode::Down);
    assert_eq!(b.list_sel, 2, "clamped to the last entry");
    press(&mut b, KeyCode::Up);
    press(&mut b, KeyCode::Char('k'));
    assert_eq!(b.list_sel, 0);
    press(&mut b, KeyCode::End);
    assert_eq!(b.list_sel, 2);
    press(&mut b, KeyCode::Home);
    press(&mut b, KeyCode::Char('x'));
    assert_eq!(b.list_sel, 0);
    // Delete the last entry: the selection follows it back.
    press(&mut b, KeyCode::End);
    press(&mut b, KeyCode::Char('d'));
    assert_eq!(b.history.entries.len(), 2);
    assert_eq!(b.list_sel, 1);
    assert!(b.take_dirty_history().is_some());
    press(&mut b, KeyCode::Delete);
    press(&mut b, KeyCode::Delete);
    press(&mut b, KeyCode::Delete);
    assert_eq!(b.history.entries.len(), 0);
    assert_eq!(b.list_sel, 0);
    b.history.push("SELECT 9");
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert_eq!(b.focus, Pane::Editor);
    assert_eq!(b.query.text(), "SELECT 9");
    let _ = newest;
    // Esc and q leave the list.
    for leave in [KeyCode::Esc, KeyCode::Char('q')] {
        b.open_history();
        press(&mut b, leave);
        assert_eq!(b.view, View::Workbench);
    }
    // Enter on an empty list does nothing.
    b.history.entries.clear();
    b.open_history();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::History);
}

#[test]
fn saved_queries_are_named_listed_inserted_and_deleted() {
    let mut b = family(false);
    ctrl(&mut b, 's');
    assert_eq!(b.message, Some(t!("msg.db_no_statement").to_string()));
    b.focus = Pane::Editor;
    typed(&mut b, "SELECT 1");
    ctrl(&mut b, 's');
    assert_eq!(b.view, View::SaveName);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.message, Some(t!("msg.db_name_required").to_string()));
    typed(&mut b, " one");
    press(&mut b, KeyCode::Backspace);
    typed(&mut b, "e");
    press(&mut b, KeyCode::Tab);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert_eq!(
        b.message,
        Some(t!("msg.db_saved_query", name = "one").to_string())
    );
    assert_eq!(b.saved.queries.len(), 1);
    assert!(b.take_dirty_saved().is_some());
    // Esc cancels naming.
    ctrl(&mut b, 's');
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
    // List: Enter inserts into the editor after a separator.
    ctrl(&mut b, 'b');
    assert_eq!(b.view, View::Saved);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.query.text(), "SELECT 1;\nSELECT 1");
    b.open_saved();
    press(&mut b, KeyCode::Char('d'));
    assert_eq!(b.saved.queries.len(), 0);
    assert!(b.take_dirty_saved().is_some());
    press(&mut b, KeyCode::Char('d'));
    assert_eq!(b.list_sel, 0);
}

#[test]
fn the_query_log_lists_what_ran_and_reloads_it() {
    let mut b = family(false);
    b.query = editor::Query::from_text("SELECT 1");
    press(&mut b, KeyCode::F(5));
    while b.query_running() {
        b.poll_query();
    }
    b.query = editor::Query::from_text("");
    ctrl(&mut b, 'l');
    assert_eq!(b.view, View::Log);
    let n = b.log.entries.len();
    assert!(n > 1);
    press(&mut b, KeyCode::End);
    assert_eq!(b.list_sel, n - 1);
    press(&mut b, KeyCode::Home);
    press(&mut b, KeyCode::Down);
    press(&mut b, KeyCode::Char('j'));
    press(&mut b, KeyCode::Up);
    press(&mut b, KeyCode::Char('k'));
    assert_eq!(b.list_sel, 0);
    press(&mut b, KeyCode::Tab);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert_eq!(b.query.text(), b.log.entries[0].sql);
    b.open_log();
    press(&mut b, KeyCode::Esc);
    b.open_log();
    press(&mut b, KeyCode::Char('q'));
    assert_eq!(b.view, View::Workbench);
    b.log.entries.clear();
    b.open_log();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Log, "nothing to reload");
}

#[test]
fn the_er_diagram_is_built_from_the_schema_and_scrolls() {
    let mut b = family(false);
    ctrl(&mut b, 'e');
    assert_eq!(b.view, View::Erd);
    assert!(b.cell_text.contains("erDiagram"), "{}", b.cell_text);
    assert!(b.cell_text.contains("child"));
    assert!(b.message.as_deref().unwrap().contains('6') || b.message.is_some());
    let last = b.cell_text.lines().count() - 1;
    press(&mut b, KeyCode::Char('j'));
    press(&mut b, KeyCode::Down);
    assert_eq!(b.view_scroll, 2);
    press(&mut b, KeyCode::PageDown);
    assert_eq!(b.view_scroll, 12.min(last));
    press(&mut b, KeyCode::End);
    assert_eq!(b.view_scroll, last);
    press(&mut b, KeyCode::PageUp);
    press(&mut b, KeyCode::Up);
    press(&mut b, KeyCode::Char('k'));
    press(&mut b, KeyCode::Home);
    assert_eq!(b.view_scroll, 0);
    press(&mut b, KeyCode::Char('y'));
    assert_eq!(b.message, Some(t!("msg.db_copied").to_string()));
    press(&mut b, KeyCode::Char('?'));
    assert_eq!(b.view, View::Erd);
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
    b.view = View::Erd;
    press(&mut b, KeyCode::Char('q'));
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn the_er_diagram_needs_a_connection_and_some_columns() {
    let mut b = Browser::new(Vec::new());
    b.generate_erd();
    assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
    let mut b = workbench(false, &[]);
    b.generate_erd();
    assert_eq!(b.message, Some(t!("msg.db_erd_empty").to_string()));
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn the_export_dialog_wraps_formats_toggles_the_clipboard_and_validates_the_path() {
    let mut b = family(false);
    b.open_export();
    assert_eq!(b.view, View::Workbench, "no results yet, nothing to export");
    preview(&mut b, "parent");
    press(&mut b, KeyCode::Char('e'));
    assert_eq!(b.view, View::Export);
    press(&mut b, KeyCode::Left);
    assert_eq!(b.export_format, export::FORMATS.len() - 1, "wraps back");
    press(&mut b, KeyCode::Right);
    assert_eq!(b.export_format, 0, "wraps forward");
    press(&mut b, KeyCode::Tab);
    assert!(b.export_clipboard);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "copied to the clipboard");
    assert_eq!(b.message, Some(t!("msg.db_copied").to_string()));
    b.open_export();
    press(&mut b, KeyCode::Tab);
    assert!(!b.export_clipboard);
    press(&mut b, KeyCode::Char('?'));
    press(&mut b, KeyCode::Backspace);
    b.export_path.clear();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.message, Some(t!("msg.db_path_required").to_string()));
    assert_eq!(b.view, View::Export);
    b.export_path = "/no/such/dir/out.csv".into();
    press(&mut b, KeyCode::Enter);
    assert!(b.message.is_some());
    assert_eq!(b.view, View::Export);
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn exporting_a_preview_names_the_insert_table() {
    let dir = scratch("export");
    let out = dir.join("p.sql");
    let mut b = family(false);
    preview(&mut b, "parent");
    b.open_export();
    b.export_format = export::FORMATS
        .iter()
        .position(|f| f.label() == "sql")
        .unwrap();
    b.export_path = out.display().to_string();
    press(&mut b, KeyCode::Enter);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("INSERT INTO") && text.contains("parent"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_creates_a_table_from_a_csv_and_refreshes_the_tree() {
    let dir = scratch("import");
    let csv = dir.join("people.csv");
    std::fs::write(&csv, "name,age\nann,31\nbob,42\n").unwrap();
    let mut b = workbench(false, &[]);
    ctrl(&mut b, 'u');
    assert_eq!(b.message, Some(t!("msg.db_read_only").to_string()));
    assert_ne!(b.view, View::Import);
    b.write_enabled = true;
    ctrl(&mut b, 'u');
    assert_eq!(b.view, View::Import);
    assert!(!b.import_is_sql_file());
    // A missing file reports the error and stays put.
    typed(&mut b, "/no/such/file.csv");
    press(&mut b, KeyCode::Enter);
    assert!(b.message.is_some());
    assert_eq!(b.view, View::Import);
    b.import_path.clear();
    typed(&mut b, &csv.display().to_string());
    press(&mut b, KeyCode::Backspace);
    typed(&mut b, "v");
    press(&mut b, KeyCode::Tab);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    assert_eq!(
        b.message,
        Some(t!("msg.db_imported", count = 2, table = "people").to_string())
    );
    assert!(b.tree.table_names().contains(&"people".to_string()));
    assert_eq!(
        b.session
            .as_mut()
            .unwrap()
            .run("SELECT name FROM people ORDER BY age")
            .unwrap()
            .1,
        [["ann"], ["bob"]]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn importing_an_empty_file_or_while_disconnected_does_nothing() {
    let dir = scratch("import-empty");
    let empty = dir.join("empty.csv");
    std::fs::write(&empty, "").unwrap();
    let mut b = workbench(true, &[]);
    b.open_import();
    b.import_path = empty.display().to_string();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.message, Some(t!("msg.db_import_empty").to_string()));
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
    b.conn = None;
    b.open_import();
    assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
    b.open_run_file();
    assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
    b.run_script("SELECT 1");
    assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
    b.view = View::Import;
    b.do_import();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_import_that_fails_part_way_reports_the_error() {
    let dir = scratch("import-fail");
    let csv = dir.join("t.csv");
    std::fs::write(&csv, "a\n1\n").unwrap();
    let mut b = workbench(true, &["CREATE TABLE t (a)"]);
    b.open_import();
    b.import_path = csv.display().to_string();
    press(&mut b, KeyCode::Enter);
    assert!(
        b.message.as_deref().unwrap().contains('t'),
        "{:?}",
        b.message
    );
    assert_ne!(b.view, View::Workbench);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn production_imports_wait_for_confirmation() {
    let dir = scratch("import-prod");
    let csv = dir.join("t.csv");
    std::fs::write(&csv, "a\n1\n").unwrap();
    let mut b = workbench(true, &[]);
    b.environments
        .insert("mem".into(), connect::Environment::Production);
    b.open_import();
    b.import_path = csv.display().to_string();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Confirm);
    assert!(!b.tree.table_names().contains(&"t".to_string()));
    press(&mut b, KeyCode::Char('y'));
    assert!(b.tree.table_names().contains(&"t".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sql_file_is_loaded_into_the_editor_and_run() {
    let dir = scratch("runfile");
    let file = dir.join("s.sql");
    std::fs::write(
        &file,
        "CREATE TABLE r (a);\nINSERT INTO r VALUES (4);\nSELECT a FROM r;",
    )
    .unwrap();
    let mut b = workbench(true, &[]);
    ctrl(&mut b, 'p');
    assert_eq!(b.view, View::Import);
    assert!(b.import_is_sql_file());
    typed(&mut b, "/no/such.sql");
    press(&mut b, KeyCode::Enter);
    assert!(b.message.is_some());
    assert_eq!(b.view, View::Import);
    b.import_path = file.display().to_string();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Confirm, "writes in the script ask first");
    assert!(!b.import_is_sql_file());
    assert_eq!(b.query.text().lines().count(), 3);
    press(&mut b, KeyCode::Char('y'));
    assert_eq!(b.grid.rows, [["4"]]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tree_filters_navigates_and_opens_detail_reports() {
    let mut b = family(false);
    b.focus = Pane::Tree;
    press(&mut b, KeyCode::Char('/'));
    assert!(b.tree.filtering);
    typed(&mut b, "chi");
    press(&mut b, KeyCode::Backspace);
    typed(&mut b, "i");
    press(&mut b, KeyCode::Down);
    assert_eq!(b.tree.filter, "chi");
    press(&mut b, KeyCode::Enter);
    assert!(!b.tree.filtering);
    assert_eq!(b.tree.filter, "chi", "Enter keeps the filter");
    press(&mut b, KeyCode::Char('/'));
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.tree.filter, "");
    press(&mut b, KeyCode::Home);
    assert_eq!(b.tree.sel, 0);
    press(&mut b, KeyCode::Down);
    press(&mut b, KeyCode::Char('j'));
    press(&mut b, KeyCode::Up);
    press(&mut b, KeyCode::Char('k'));
    press(&mut b, KeyCode::PageDown);
    press(&mut b, KeyCode::PageUp);
    press(&mut b, KeyCode::End);
    assert_eq!(b.tree.sel, b.tree.rows().len() - 1);
    press(&mut b, KeyCode::Home);
    // Left collapses, Right expands, Space/Enter toggle a non-object row.
    press(&mut b, KeyCode::Left);
    let collapsed = b.tree.rows().len();
    press(&mut b, KeyCode::Right);
    assert!(b.tree.rows().len() > collapsed);
    press(&mut b, KeyCode::Char(' '));
    assert_eq!(b.tree.rows().len(), collapsed);
    press(&mut b, KeyCode::Enter);
    assert!(b.tree.rows().len() > collapsed);
    // Each detail key reports into the results grid.
    for k in ['i', 'f', 'g', 'x', 's'] {
        select_table(&mut b, "child");
        b.focus = Pane::Tree;
        b.grid.set(Vec::new(), Vec::new());
        press(&mut b, KeyCode::Char(k));
        assert_eq!(b.focus, Pane::Results, "key {k}: {:?}", b.message);
        assert!(
            b.grid_source
                .as_ref()
                .is_some_and(|(sql, _)| sql.contains("child"))
        );
        assert!(!b.editable());
    }
    select_table(&mut b, "child");
    b.focus = Pane::Tree;
    press(&mut b, KeyCode::Enter);
    assert!(
        b.grid.headers.contains(&"name".to_string()),
        "{:?}",
        b.grid.headers
    );
    // `m` marks, `e` exports, `r` refreshes, `A` copies for the assistant.
    b.focus = Pane::Tree;
    press(&mut b, KeyCode::Char('r'));
    select_table(&mut b, "child");
    press(&mut b, KeyCode::Char('A'));
    assert!(b.message.is_some());
    press(&mut b, KeyCode::Char('?'));
}

#[test]
fn the_editor_pane_edits_moves_and_drives_the_completion_popup() {
    let mut b = family(false);
    b.focus = Pane::Editor;
    let pages = Pages {
        editor: 4,
        ..Pages::default()
    };
    let send = |b: &mut Browser, code| {
        b.handle_key(crate::test_support::key(code), pages);
    };
    typed(&mut b, "select * from pa");
    assert!(b.popup.is_some());
    send(&mut b, KeyCode::Down);
    send(&mut b, KeyCode::Up);
    send(&mut b, KeyCode::Esc);
    assert!(b.popup.is_none());
    assert_eq!(b.view, View::Workbench, "Esc only closed the popup");
    typed(&mut b, "r");
    assert!(b.popup.is_some());
    send(&mut b, KeyCode::Down);
    send(&mut b, KeyCode::Tab);
    assert_eq!(b.query.text(), "select * from parent");
    // Editing keys.
    send(&mut b, KeyCode::Enter);
    typed(&mut b, "ab");
    send(&mut b, KeyCode::Backspace);
    send(&mut b, KeyCode::Left);
    send(&mut b, KeyCode::Delete);
    assert_eq!(b.query.text(), "select * from parent\n");
    send(&mut b, KeyCode::Home);
    send(&mut b, KeyCode::End);
    send(&mut b, KeyCode::Up);
    send(&mut b, KeyCode::Right);
    send(&mut b, KeyCode::Down);
    send(&mut b, KeyCode::PageUp);
    send(&mut b, KeyCode::PageDown);
    send(&mut b, KeyCode::F(12));
    // A Ctrl chord the workbench did not claim types nothing.
    ctrl(&mut b, 'z');
    assert_eq!(b.query.text(), "select * from parent\n");
    // Alt+Shift+F beautifies the statement at the cursor.
    b.query = editor::Query::from_text("select a,b from t where a=1");
    b.handle_key(
        vix_input::KeyEvent::new(KeyCode::Char('F'), KeyModifiers::ALT),
        pages,
    );
    assert!(b.query.text().contains('\n'), "{}", b.query.text());
    b.query = editor::Query::from_text("");
    b.format_at_cursor();
    assert_eq!(b.query.text(), "");
}

#[test]
fn the_results_pane_navigates_sorts_filters_and_copies() {
    let mut b = family(false);
    preview(&mut b, "parent");
    for code in [
        KeyCode::Down,
        KeyCode::Char('j'),
        KeyCode::Up,
        KeyCode::Char('k'),
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::End,
        KeyCode::Home,
        KeyCode::Right,
        KeyCode::Char('l'),
        KeyCode::Left,
        KeyCode::Char('h'),
        KeyCode::Char('s'),
        KeyCode::Char('?'),
    ] {
        press(&mut b, code);
    }
    press(&mut b, KeyCode::Char('/'));
    assert!(b.grid.filtering);
    typed(&mut b, "be");
    press(&mut b, KeyCode::Backspace);
    press(&mut b, KeyCode::Down);
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.grid.filter, "b");
    press(&mut b, KeyCode::Char('/'));
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.grid.filter, "");
    press(&mut b, KeyCode::Char('y'));
    let cell = vix_data_grid::copied(vix_data_grid::GridCommand::CopyCell, 1);
    assert_eq!(b.message, Some(cell));
    b.message = None;
    press(&mut b, KeyCode::Char('Y'));
    let rows = vix_data_grid::copied(vix_data_grid::GridCommand::CopyRows, 1);
    assert_eq!(b.message, Some(rows));
    press(&mut b, KeyCode::Char('v'));
    assert_eq!(b.view, View::Cell);
    assert_ne!(b.cell_text, "");
    press(&mut b, KeyCode::Esc);
    press(&mut b, KeyCode::Char('A'));
    assert!(b.message.is_some());
}

#[test]
fn c_charts_a_label_and_number_result_or_says_it_cannot() {
    let mut b = workbench(
        false,
        &[
            "CREATE TABLE s (k TEXT, n INTEGER)",
            "INSERT INTO s VALUES ('a', 3), ('b', 9)",
        ],
    );
    b.focus = Pane::Results;
    b.grid.set(vec!["k".into()], vec![vec!["a".into()]]);
    press(&mut b, KeyCode::Char('c'));
    assert_eq!(b.message, Some(t!("msg.db_chart_needs_number").to_string()));
    b.grid.set(
        vec!["k".into(), "n".into()],
        vec![vec!["a".into(), "3".into()], vec!["b".into(), "9".into()]],
    );
    press(&mut b, KeyCode::Char('c'));
    assert_eq!(b.view, View::Cell);
    assert!(b.cell_text.contains('a') && b.cell_text.contains('b'));
}

#[test]
fn insert_statement_separates_with_a_semicolon_only_when_needed() {
    let mut b = workbench(false, &[]);
    b.insert_statement("SELECT 1");
    assert_eq!(b.query.text(), "SELECT 1");
    b.insert_statement("SELECT 2");
    assert_eq!(b.query.text(), "SELECT 1;\nSELECT 2");
    b.query = editor::Query::from_text("SELECT 1;");
    b.insert_statement("SELECT 2");
    assert_eq!(b.query.text(), "SELECT 1;\nSELECT 2");
}

#[test]
fn export_unclaimed_key_empty_popup_tab_and_empty_results_actions() {
    let mut b = workbench(false, &[]);
    b.view = View::Export;
    press(&mut b, KeyCode::Home);
    assert_eq!(b.view, View::Export);
    b.view = View::Workbench;

    // Tab with an out-of-bounds popup selection simply closes the popup.
    b.focus = Pane::Editor;
    b.popup = Some(crate::Popup {
        start: 0,
        items: Vec::new(),
        sel: 0,
    });
    press(&mut b, KeyCode::Tab);
    assert!(b.popup.is_none());

    // y / Y / v on an empty results grid are no-ops.
    b.focus = Pane::Results;
    b.grid = crate::results::Grid::default();
    for ch in ['y', 'Y', 'v'] {
        press(&mut b, KeyCode::Char(ch));
    }
    assert_eq!(b.view, View::Workbench);
}
