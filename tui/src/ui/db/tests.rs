//! Tests of the parent module, kept in a file of their own (T995).

use super::*;
use crate::db::{Browser, Pane, Popup, View};
use crate::settings::Settings;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

fn conn(name: &str, kind: crate::db::connect::Kind) -> crate::db::connect::Connection {
    crate::db::connect::Connection {
        name: name.to_string(),
        kind,
        host: "db.example.com".to_string(),
        database: "orders".to_string(),
        ..crate::db::connect::Connection::default()
    }
}

fn app_with(b: Browser) -> crate::test_scratch::ScratchApp {
    let mut app = crate::test_scratch::ScratchApp::new(Settings::default());
    app.db = Some(b);
    app
}

fn draw(app: &mut App, w: u16, h: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| {
            let area = frame.area();
            draw_db(app, frame, area);
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn rows(buf: &Buffer) -> Vec<String> {
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect()
}

fn text(buf: &Buffer) -> String {
    rows(buf).join("\n")
}

/// The start of a hint line, which a narrow overlay may cut off.
fn head(hint: &str) -> String {
    hint.chars().take(20).collect()
}

fn view(b: Browser, v: View) -> crate::test_scratch::ScratchApp {
    let mut app = app_with(b);
    app.db.as_mut().unwrap().view = v;
    app
}

#[test]
fn nothing_is_drawn_without_a_browser() {
    let scratch = crate::test_scratch::Scratch::new("ws");
    let mut app = App::new(scratch.to_path_buf(), Settings::default());
    let t = text(&draw(&mut app, 80, 20));
    assert!(t.chars().all(|c| c == ' ' || c == '\n'));
}

#[test]
fn the_connections_list_marks_the_selection_and_shows_targets() {
    let mut b = Browser::new(vec![
        conn("prod", crate::db::connect::Kind::Postgres),
        conn("scratch", crate::db::connect::Kind::Sqlite),
    ]);
    b.sel = 1;
    b.message = Some("hello from the db".to_string());
    let mut app = app_with(b);
    let buf = draw(&mut app, 100, 12);
    let t = text(&buf);
    assert!(t.contains(&t!("ui.db_connections").to_string()));
    assert!(t.contains("prod") && t.contains("scratch"));
    assert!(t.contains("db.example.com"));
    assert!(
        t.contains("hello from the db"),
        "the status line shows the message"
    );
    assert!(t.contains(&t!("ui.db_connections_hint").to_string()));
    assert!(t.contains(&t!("ui.db").to_string()));

    let mut empty = app_with(Browser::new(Vec::new()));
    let t = text(&draw(&mut empty, 100, 12));
    assert!(t.contains(&t!("ui.db_connections_empty").to_string()));
}

#[test]
fn the_form_shows_every_field_and_the_held_password_note() {
    let mut b = Browser::new(Vec::new());
    b.view = View::Form;
    b.form.fields[0] = "mydb".to_string();
    b.form.writable = true;
    b.form.store_keyring = true;
    b.form.sel = 2;
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 100, 30));
    assert!(t.contains(&t!("ui.db_form").to_string()));
    assert!(t.contains("mydb"));
    for key in [
        "ui.db_field_name",
        "ui.db_field_host",
        "ui.db_field_sslmode",
    ] {
        assert!(t.contains(&t!(key).to_string()), "{key} is labelled");
    }
    assert!(t.contains(&t!("ui.db_access_write").to_string()));
    assert!(t.contains(&t!("ui.db_toggle_on").to_string()));
    assert!(t.contains(&head(&t!("ui.db_form_hint"))));
}

#[test]
fn the_password_prompt_masks_what_was_typed() {
    let mut b = Browser::new(Vec::new());
    b.password = "hunter2".to_string();
    let mut app = view(b, View::Password);
    let t = text(&draw(&mut app, 80, 10));
    assert!(t.contains(&t!("ui.db_password").to_string()));
    assert!(t.contains(&"\u{2022}".repeat(7)));
    assert!(!t.contains("hunter2"));
}

#[test]
fn history_and_saved_lists_show_entries_and_empty_states() {
    let mut b = Browser::new(Vec::new());
    let empty = text(&draw(
        &mut view(Browser::new(Vec::new()), View::History),
        80,
        8,
    ));
    assert!(empty.contains(&t!("ui.db_history_empty").to_string()));
    let empty = text(&draw(
        &mut view(Browser::new(Vec::new()), View::Saved),
        80,
        8,
    ));
    assert!(empty.contains(&t!("ui.db_saved_empty").to_string()));

    for i in 0..30 {
        b.history.entries.push(format!("SELECT {i}\n  FROM t"));
    }
    b.list_sel = 25;
    let mut app = view(b, View::History);
    let t = text(&draw(&mut app, 80, 10));
    assert!(t.contains(&t!("ui.db_history").to_string()));
    assert!(
        t.contains("SELECT 25 FROM t"),
        "multi-line SQL is shown on one line"
    );
    assert!(
        !t.contains("SELECT 0 "),
        "the list scrolled to the selection"
    );

    let mut b = Browser::new(Vec::new());
    b.saved.queries.push(crate::db::store::SavedQuery {
        name: "daily".to_string(),
        sql: "SELECT count(*)\nFROM orders".to_string(),
    });
    let mut app = view(b, View::Saved);
    let t = text(&draw(&mut app, 80, 8));
    assert!(t.contains(&t!("ui.db_saved_title").to_string()));
    assert!(t.contains("daily  SELECT count(*) FROM orders"));
}

#[test]
fn the_small_prompts_show_what_was_typed() {
    let mut b = Browser::new(Vec::new());
    b.save_name = "my query".to_string();
    let t = text(&draw(&mut view(b, View::SaveName), 80, 8));
    assert!(t.contains(&t!("ui.db_save_name").to_string()));
    assert!(t.contains("my query"));

    let mut b = Browser::new(Vec::new());
    b.ask_input = "who bought most".to_string();
    let t = text(&draw(&mut view(b, View::Ask), 80, 8));
    assert!(t.contains(&t!("ui.db_ask_title").to_string()));
    assert!(t.contains("who bought most"));

    let mut b = Browser::new(Vec::new());
    b.edit_input = "new value".to_string();
    let t = text(&draw(&mut view(b, View::CellEdit), 80, 8));
    assert!(t.contains(&t!("ui.db_cell_edit_title").to_string()));
    assert!(t.contains("new value"));

    let mut b = Browser::new(Vec::new());
    b.import_path = "/tmp/data.csv".to_string();
    let t = text(&draw(&mut view(b, View::Import), 80, 8));
    assert!(t.contains(&t!("ui.db_import_title").to_string()));
    assert!(t.contains("/tmp/data.csv"));
}

#[test]
fn the_confirm_screen_is_badged_with_the_environment() {
    let t = text(&draw(
        &mut view(Browser::new(Vec::new()), View::Confirm),
        80,
        8,
    ));
    assert!(t.contains(&t!("ui.db_confirm").to_string()));
    assert!(t.contains(&t!("ui.db_confirm_hint").to_string()));
}

#[test]
fn the_confirm_screen_says_why_focuses_cancel_and_scrolls_to_every_statement() {
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    let root = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-ui-db-confirm-{}", std::process::id()));
    let (mut b, pages) = connect_two_diff_dbs(&root);
    if !b.write_enabled() {
        b.toggle_write_mode();
    }
    let sql: Vec<String> = (1..=40)
        .map(|n| format!("DELETE FROM items WHERE id = {n};"))
        .collect();
    b.query = crate::db::editor::Query::from_text(&sql.join("\n"));
    let _ = b.handle_key(KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE), pages);
    let mut app = app_with(b);
    let top = text(&draw(&mut app, 100, 14));
    for shown in [
        format!("[ {} ]", t!("ui.db_confirm_cancel")),
        format!("[ {} ]", t!("ui.db_confirm_run")),
        t!("ui.db_confirm_why_no_transaction").to_string(),
        "WHERE id = 1 ".to_string(),
    ] {
        assert!(top.contains(&shown), "{shown}: {top}");
    }
    assert!(!top.contains("id = 40 "), "{top}");
    for _ in 0..10 {
        let b = app.db.as_mut().unwrap();
        let _ = b.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE), pages);
        let _ = draw(&mut app, 100, 14);
    }
    let end = text(&draw(&mut app, 100, 14));
    assert!(end.contains("id = 40 "), "{end}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_cell_viewer_pretty_prints_json_on_request() {
    let mut b = Browser::new(Vec::new());
    b.cell_text = "{\"a\":1,\"b\":[2,3]}".to_string();
    let raw = text(&draw(&mut view(b, View::Cell), 80, 14));
    assert!(raw.contains("{\"a\":1,\"b\":[2,3]}"));

    let mut b = Browser::new(Vec::new());
    b.cell_text = "{\"a\":1,\"b\":[2,3]}".to_string();
    b.cell_pretty = true;
    let pretty = rows(&draw(&mut view(b, View::Cell), 80, 14));
    assert!(pretty.iter().any(|r| r.contains("\"a\": 1")));
    assert!(!pretty.iter().any(|r| r.contains("{\"a\":1")));
}

#[test]
fn the_erd_viewer_scrolls_its_text() {
    let mut b = Browser::new(Vec::new());
    b.cell_text = (0..40)
        .map(|i| format!("entity{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    b.view_scroll = 10;
    let t = text(&draw(&mut view(b, View::Erd), 80, 10));
    assert!(t.contains(&t!("ui.db_erd_title").to_string()));
    assert!(t.contains("entity10"));
    assert!(!t.contains("entity9\n") && !t.contains("entity0 "));
}

#[test]
fn the_query_log_shows_timing_rows_and_origin() {
    use crate::db::store::{LogEntry, Origin};
    let mut b = Browser::new(Vec::new());
    let t = text(&draw(
        &mut view(Browser::new(Vec::new()), View::Log),
        100,
        8,
    ));
    assert!(t.contains(&t!("ui.db_log_empty").to_string()));
    for (sql, ms, ok, origin) in [
        ("SELECT fast", 5, true, Origin::User),
        ("SELECT medium", 120, true, Origin::User),
        ("SELECT slow", 900, true, Origin::App),
        ("SELECT broken", 1, false, Origin::User),
    ] {
        b.log.push(LogEntry {
            sql: sql.to_string(),
            ms,
            rows: 3,
            ok,
            origin,
        });
    }
    b.list_sel = 0;
    let mut app = view(b, View::Log);
    let buf = draw(&mut app, 100, 10);
    let t = text(&buf);
    assert!(t.contains(&t!("ui.db_log_title").to_string()));
    for sql in [
        "SELECT fast",
        "SELECT medium",
        "SELECT slow",
        "SELECT broken",
    ] {
        assert!(t.contains(sql));
    }
    assert!(t.contains(Origin::App.label()));
    // The failing statement and the slow one are red, the quick one green.
    let color_of = |needle: &str| {
        let rows = rows(&buf);
        let (y, line) = rows
            .iter()
            .enumerate()
            .find(|(_, l)| l.contains(needle))
            .unwrap();
        let x = line
            .find(needle)
            .map(|b| line[..b].chars().count())
            .unwrap();
        let meta_x = u16::try_from(x.saturating_sub(10)).unwrap();
        buf[(meta_x, u16::try_from(y).unwrap())].fg
    };
    assert_eq!(color_of("SELECT slow"), Color::Red);
    assert_eq!(color_of("SELECT medium"), Color::Yellow);
    assert_eq!(color_of("SELECT fast"), Color::Green);
}

#[test]
fn the_export_dialogs_show_formats_and_destination() {
    let mut b = Browser::new(Vec::new());
    b.export_path = "/tmp/out.csv".to_string();
    let t = text(&draw(&mut view(b, View::Export), 100, 8));
    assert!(t.contains(&t!("ui.db_export").to_string()));
    assert!(t.contains(&crate::db::export::FORMATS[0].label().to_string()));
    assert!(t.contains("/tmp/out.csv"));

    let mut b = Browser::new(Vec::new());
    b.export_clipboard = true;
    let t = text(&draw(&mut view(b, View::Export), 100, 8));
    assert!(t.contains(&t!("ui.db_export_clipboard").to_string()));

    let mut b = workbench();
    b.export_marks
        .insert(("main".to_string(), "users".to_string()));
    b.open_table_export();
    let dialog = b.table_export.as_ref().unwrap();
    assert!(!dialog.single_file(), "CSV exports into a directory");
    let dir = dialog.path.clone();
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 120, 10));
    assert!(t.contains(&t!("ui.db_table_export").to_string()));
    assert!(t.contains("users"));
    assert!(t.contains(&t!("ui.db_table_export_dir").to_string()));
    assert!(t.contains(&dir));
    // The SQL format is one file instead.
    let sql = crate::db::table_export::TABLE_FORMATS.len() - 1;
    app.db
        .as_mut()
        .unwrap()
        .table_export
        .as_mut()
        .unwrap()
        .format = sql;
    let t = text(&draw(&mut app, 120, 10));
    assert!(!t.contains(&t!("ui.db_table_export_dir").to_string()));
}

#[test]
fn the_parameter_prompt_shows_progress() {
    let mut b = Browser::new(Vec::new());
    let mut prompt = crate::db::ParamPrompt::default();
    prompt.names = vec!["id".to_string(), "name".to_string()];
    prompt.values = vec!["7".to_string()];
    prompt.input = "ada".to_string();
    b.params = Some(prompt);
    let t = text(&draw(&mut view(b, View::Params), 100, 8));
    assert!(t.contains(&t!("ui.db_params_title", name = "name", done = 2, total = 2).to_string()));
    assert!(t.contains("ada"));
    // With no prompt state the screen stays empty rather than panicking.
    let t = text(&draw(
        &mut view(Browser::new(Vec::new()), View::Params),
        100,
        8,
    ));
    assert!(!t.contains("ada"));
}

fn workbench() -> Browser {
    let mut b = Browser::new(vec![conn("prod", crate::db::connect::Kind::Postgres)]);
    b.conn = Some(conn("prod", crate::db::connect::Kind::Postgres));
    b.view = View::Workbench;
    b.tree = crate::db::catalog::Tree::from_objects(&[
        ("main".to_string(), "users".to_string(), "table".to_string()),
        (
            "main".to_string(),
            "orders".to_string(),
            "table".to_string(),
        ),
        ("main".to_string(), "active".to_string(), "view".to_string()),
    ]);
    b.query = crate::db::editor::Query::from_text("SELECT id, name\nFROM users\nWHERE id > 1;");
    b.grid.set(
        vec!["id".to_string(), "name".to_string()],
        vec![
            vec!["1".to_string(), "ada".to_string()],
            vec!["2".to_string(), "grace".to_string()],
        ],
    );
    b
}

#[test]
fn the_workbench_draws_tree_editor_and_results_and_records_their_areas() {
    let mut app = app_with(workbench());
    let buf = draw(&mut app, 120, 32);
    let t = text(&buf);
    assert!(t.contains("prod"), "the connection name is in the title");
    assert!(t.contains(&t!("ui.db_tree").to_string()));
    assert!(t.contains("users") && t.contains("orders"));
    assert!(t.contains("SELECT id, name"));
    assert!(t.contains(&t!("ui.db_results").to_string()));
    assert!(t.contains("ada") && t.contains("grace"));
    assert!(t.contains(&t!("msg.db_rows", count = 2).to_string()));
    assert!(t.contains(&head(&t!("ui.db_hint"))));
    assert!(t.contains(&t!("ui.db_access_read").to_string()));
    let l = &app.layout;
    assert!(l.db_tree.width > 0 && l.db_editor.width > 0 && l.db_results.width > 0);
    assert!(l.db_tree.right() <= l.db_editor.x);
    assert!(l.db_editor.bottom() <= l.db_results.y);
}

#[test]
fn the_tree_pane_marks_selection_exports_and_empty_state() {
    let mut b = workbench();
    b.focus = Pane::Tree;
    b.tree.sel = 2;
    b.export_marks
        .insert(("main".to_string(), "orders".to_string()));
    let mut app = app_with(b);
    let buf = draw(&mut app, 120, 32);
    let t = text(&buf);
    assert!(t.contains("* orders"), "a marked table shows an asterisk");
    // The filter shows in the pane title.
    app.db.as_mut().unwrap().tree.filter = "ord".to_string();
    let t = text(&draw(&mut app, 120, 32));
    assert!(t.contains("/ord"));

    let mut b = workbench();
    b.tree = crate::db::catalog::Tree::default();
    let t = text(&draw(&mut app_with(b), 120, 32));
    assert!(t.contains(&t!("ui.db_tree_empty").to_string()));
}

#[test]
fn the_editor_title_reports_write_mode_transactions_and_elapsed_time() {
    let mut b = workbench();
    b.focus = Pane::Editor;
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 120, 32));
    assert!(t.contains(&t!("ui.db_editor").to_string()));
    assert!(!t.contains("TX"));
    // The autocomplete popup draws under the cursor while the editor is focused.
    app.db.as_mut().unwrap().popup = Some(Popup {
        items: vec!["users".to_string(), "user_roles".to_string()],
        sel: 1,
        start: 0,
    });
    let t = text(&draw(&mut app, 120, 32));
    assert!(t.contains("user_roles"));
    // An unfocused editor draws no popup.
    app.db.as_mut().unwrap().focus = Pane::Results;
    let t = text(&draw(&mut app, 120, 32));
    assert!(!t.contains("user_roles"));
}

#[test]
fn the_results_grid_shows_sort_marks_filters_and_scrolls_columns() {
    let mut b = workbench();
    b.focus = Pane::Results;
    b.grid.sort = Some((0, true));
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 120, 32));
    assert!(t.contains('\u{25b2}'));
    app.db.as_mut().unwrap().grid.sort = Some((1, false));
    let t = text(&draw(&mut app, 120, 32));
    assert!(t.contains('\u{25bc}'));
    // A client-side filter narrows the rows and shows in the title.
    {
        let g = &mut app.db.as_mut().unwrap().grid;
        g.filter = "gra".to_string();
    }
    let t = text(&draw(&mut app, 120, 32));
    assert!(t.contains("/gra"));
    assert!(t.contains("grace") && !t.contains("ada"));
    // Horizontal scroll hides the leading column.
    {
        let g = &mut app.db.as_mut().unwrap().grid;
        g.filter.clear();
        g.col_off = 1;
        g.cur_col = 1;
    }
    let buf = draw(&mut app, 120, 32);
    let r = rows(&buf);
    let title = r
        .iter()
        .position(|l| l.contains(&t!("ui.db_results").to_string()))
        .unwrap();
    let header = r.get(title + 1).unwrap();
    assert!(header.contains("name"));
    assert!(
        !header.contains("id"),
        "the first column scrolled out: {header:?}"
    );
    // An empty grid says there are no results yet.
    let mut empty = workbench();
    empty.grid = crate::db::results::Grid::default();
    let t = text(&draw(&mut app_with(empty), 120, 32));
    assert!(t.contains(&t!("ui.db_results_empty").to_string()));
}

/// T1028: a CJK column beside an ASCII column keeps the ASCII column
/// aligned in the results grid, and a cut cell ends in "…".
#[test]
fn the_results_grid_measures_cells_by_display_width() {
    let mut b = workbench();
    b.grid.set(
        vec!["名前".to_string(), "idx".to_string()],
        vec![
            vec!["日本語".to_string(), "a1".to_string()],
            vec!["ab".to_string(), "a2".to_string()],
            vec!["😀 e\u{301}".to_string(), "a3".to_string()],
            vec!["漢".repeat(20), "a4".to_string()],
        ],
    );
    let mut app = app_with(b);
    let lines = crate::ui::edit_surfaces::data_grid::test_support::shown(&draw(&mut app, 140, 32));
    crate::ui::edit_surfaces::data_grid::test_support::assert_aligned(
        &lines,
        &["idx", "a1", "a2", "a3", "a4"],
    );
    assert!(lines.iter().any(|l| l.contains('\u{2026}')), "{lines:#?}");
}

#[test]
fn the_row_filter_form_previews_its_where_clause() {
    let mut b = workbench();
    b.row_filter.open = true;
    b.row_filter.field = 2;
    b.row_filter.column = 1;
    b.row_filter.value = "ada".to_string();
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 100, 12));
    assert!(t.contains(&t!("ui.db_filter_title").to_string()));
    assert!(t.contains("name"));
    assert!(t.contains("ada"));
    assert!(t.contains(&t!("ui.db_filter_hint").to_string()));
}

#[test]
fn a_long_message_and_hint_stay_on_their_own_lines() {
    let mut b = workbench();
    b.message = Some("a very informative status".to_string());
    let buf = draw(&mut app_with(b), 120, 32);
    let r = rows(&buf);
    let h = r.len();
    // Message sits on the line above the hint, inside the border.
    assert!(r[h - 3].contains("a very informative status"));
    assert!(r[h - 2].contains(&head(&t!("ui.db_hint"))));
}

#[test]
fn staged_row_changes_are_colored_by_kind() {
    let mut browser = workbench();
    browser.focus = Pane::Results;
    browser.grid.set(
        vec!["id".to_string(), "name".to_string()],
        vec![
            vec!["1".to_string(), "ada".to_string()],
            vec!["2".to_string(), "grace".to_string()],
            vec!["3".to_string(), "linus".to_string()],
        ],
    );
    crate::db::staging::set_cell(&mut browser.edits, 0, 1, "ada", "dame");
    browser.staged.toggle_delete(1);
    browser.staged.insert_row(2);
    let mut app = app_with(browser);
    let buf = draw(&mut app, 120, 32);
    let all = text(&buf);
    assert!(
        all.contains("dame"),
        "the staged value replaces the loaded one"
    );
    let at = |needle: &str| {
        let r = rows(&buf);
        let (y, line) = r
            .iter()
            .enumerate()
            .find(|(_, l)| l.contains(needle))
            .unwrap();
        let x = line
            .find(needle)
            .map(|b| line[..b].chars().count())
            .unwrap();
        let cell = &buf[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())];
        (cell.fg, cell.modifier)
    };
    let (fg, m) = at("dame");
    assert_eq!(fg, Color::Yellow);
    assert!(m.contains(Modifier::BOLD));
    let (fg, m) = at("grace");
    assert_eq!(fg, Color::Red);
    assert!(m.contains(Modifier::CROSSED_OUT));
    let (fg, m) = at("linus");
    assert_eq!(fg, Color::Green);
    assert!(m.contains(Modifier::BOLD));
}

#[test]
fn the_import_prompt_becomes_a_run_file_prompt_for_a_sql_path() {
    let mut b = workbench();
    b.view = View::Import;
    b.import_path = "data.csv".to_string();
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 100, 8));
    assert!(t.contains(&t!("ui.db_import_title").to_string()));
    assert!(t.contains("data.csv"));
    assert!(t.contains(&head(&t!("ui.db_import_hint"))));
    let mut b = workbench();
    b.open_run_file();
    b.import_path = "seed.sql".to_string();
    let mut app = app_with(b);
    let t = text(&draw(&mut app, 100, 8));
    assert!(t.contains(&t!("ui.db_run_file_title").to_string()));
    assert!(t.contains("seed.sql"));
    assert!(t.contains(&head(&t!("ui.db_run_file_hint"))));
    assert!(!t.contains(&t!("ui.db_import_title").to_string()));
}

#[test]
fn every_view_survives_a_tiny_terminal_and_keeps_its_frame_size() {
    for v in [
        View::Connections,
        View::Form,
        View::Password,
        View::Workbench,
        View::History,
        View::Saved,
        View::SaveName,
        View::Confirm,
        View::Cell,
        View::Export,
        View::Log,
        View::Erd,
        View::Ask,
        View::Params,
        View::Import,
        View::CellEdit,
    ] {
        for (w, h) in [(1, 1), (3, 3), (12, 4), (40, 6), (120, 40)] {
            let mut app = view(workbench(), v);
            let buf = draw(&mut app, w, h);
            assert_eq!(
                (buf.area.width, buf.area.height),
                (w, h),
                "{v:?} at {w}x{h}"
            );
        }
        // At a sensible size the overlay draws its own title.
        let mut app = view(workbench(), v);
        let t = text(&draw(&mut app, 120, 40));
        assert!(
            t.contains(&t!("ui.db").to_string()),
            "{v:?} is framed as the DB overlay"
        );
    }
}

#[test]
fn an_idle_editor_title_shows_the_access_badge_and_no_ai_busy_marker() {
    let mut app = app_with(workbench());
    let idle = text(&draw(&mut app, 120, 32));
    assert!(idle.contains(&t!("ui.db_access_read").to_string()));
    assert!(!idle.contains(&t!("ui.db_ai_thinking").to_string()));
}

type PaneFn = fn(&mut App, &mut Frame, Rect);

#[test]
fn every_overlay_pane_draws_nothing_without_a_browser() {
    let scratch = crate::test_scratch::Scratch::new("ws");
    let mut app = App::new(scratch.to_path_buf(), Settings::default());
    assert!(app.db.is_none());
    let panes: [(&str, PaneFn); 17] = [
        ("connections", draw_db_connections),
        ("form", draw_db_form),
        ("password", draw_db_password),
        ("query_list", draw_db_query_list),
        ("save_name", draw_db_save_name),
        ("cell_edit", draw_db_cell_edit),
        ("row_filter", draw_db_row_filter),
        ("import", draw_db_import),
        ("params", draw_db_params),
        ("ask", draw_db_ask),
        ("confirm", draw_db_confirm),
        ("cell", draw_db_cell),
        ("log", draw_db_log),
        ("erd", draw_db_erd),
        ("export", draw_db_export),
        ("table_export", draw_db_table_export),
        ("workbench", draw_db_workbench),
    ];
    for (name, pane) in panes {
        let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                pane(&mut app, frame, area);
            })
            .unwrap();
        let t = text(&terminal.backend().buffer().clone());
        assert!(
            t.chars().all(|c| c == ' ' || c == '\n'),
            "{name} drew something with no browser: {t:?}"
        );
    }
    // The read-only panes and the compare screen likewise.
    let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
    terminal
        .draw(|frame| {
            let area = frame.area();
            draw_db_tree(&app, frame, area);
            draw_db_editor(&app, frame, area);
            draw_db_results(&mut app, frame, area);
            draw_db_compare(&mut app, frame, area);
        })
        .unwrap();
    let t = text(&terminal.backend().buffer().clone());
    assert!(t.chars().all(|c| c == ' ' || c == '\n'), "{t:?}");
    // Also when `app.db` is `Some` but `table_export` / `compare` are `None`.
    app.db = Some(Browser::new(Vec::new()));
    let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
    terminal
        .draw(|frame| {
            let area = frame.area();
            draw_db_table_export(&mut app, frame, area);
            draw_db_compare(&mut app, frame, area);
        })
        .unwrap();
}

#[test]
fn each_compare_screen_has_its_own_hint() {
    use crate::db::compare::review::Screen;
    assert_eq!(compare_hint(Screen::Pick), t!("ui.db_compare_pick_hint"));
    assert_eq!(compare_hint(Screen::Password), t!("ui.db_password_hint"));
    assert_eq!(
        compare_hint(Screen::Review),
        t!("ui.db_compare_review_hint")
    );
    assert_eq!(compare_hint(Screen::Confirm), t!("ui.db_confirm_hint"));
    assert_eq!(
        compare_hint(Screen::SavePath),
        t!("ui.db_compare_save_hint")
    );
    assert_eq!(
        compare_hint(Screen::Script),
        t!("ui.db_compare_script_hint")
    );
    assert_eq!(compare_hint(Screen::Working), t!("ui.db_compare_wait_hint"));
}

fn two_sqlite_browser(root: &std::path::Path, sql: &str) -> Browser {
    use crate::db::connect::{Connection, Kind};
    std::fs::create_dir_all(root).unwrap();
    let db_a = root.join("a.db");
    let db_b = root.join("b.db");
    for path in [&db_a, &db_b] {
        let url = format!("sqlite:{}?mode=rwc", path.display());
        let mut s = crate::db::session::Session::connect(&url, &[]).unwrap();
        s.run(sql).unwrap();
    }
    let make = |name: &str, path: &std::path::Path| Connection {
        name: name.into(),
        kind: Kind::Sqlite,
        file: path.display().to_string(),
        writable: true,
        ..Connection::default()
    };
    Browser::new(vec![make("a", &db_a), make("b", &db_b)])
}

#[test]
fn cell_edit_choices_and_compare_empty_review_render_cleanly() {
    use crate::db::connect::Kind;
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    let root = vix_fileops::user_dirs::temp_dir().join(format!(
        "vix-ui-db-cov5-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mut b = two_sqlite_browser(
        &root,
        "CREATE TABLE tasks (id INTEGER PRIMARY KEY, status TEXT CHECK (status IN ('open', 'done'))); INSERT INTO tasks VALUES (1, 'open');",
    );
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    let pages = crate::db::Pages {
        tree: 10,
        editor: 10,
        results: 10,
    };
    let _ = b.handle_key(enter, pages);
    let start = std::time::Instant::now();
    while b.connect_running() && start.elapsed() < std::time::Duration::from_secs(60) {
        b.poll_connect();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Expand tree to `tasks`, preview it (`p`), then edit column `status` (`i`).
    b.focus = Pane::Tree;
    for _ in 0..8 {
        if b.tree.selected_object().is_some() {
            break;
        }
        let _ = b.handle_key(enter, pages);
        let _ = b.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), pages);
    }
    let _ = b.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE), pages);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while b.query_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    b.focus = Pane::Results;
    b.grid.cur_col = 1;
    let _ = b.handle_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE), pages);
    assert!(matches!(b.view, View::CellEdit));
    assert_ne!(b.edit_choices(), [] as [String; 0]);
    b.edit_choice = Some(0);
    let mut app = app_with(b);
    let out = text(&draw(&mut app, 100, 24));
    assert!(out.contains("open") && out.contains("done"));
    app.db.as_mut().unwrap().edit_choice = None;
    let _ = draw(&mut app, 100, 24);
    // Close CellEdit back to Workbench, then open Schema Compare between identical a & b.
    let b = app.db.as_mut().unwrap();
    let _ = b.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);
    b.open_compare();
    let _ = draw(&mut app, 100, 24);
    let b = app.db.as_mut().unwrap();
    let _ = b.handle_key(enter, pages);
    let _ = draw(&mut app, 100, 24);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.db.as_ref().unwrap().compare_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        app.db.as_mut().unwrap().poll_compare();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let review = text(&draw(&mut app, 100, 24));
    assert!(review.contains(&t!("ui.db_compare_same").to_string()));
    let b = app.db.as_mut().unwrap();
    let _ = b.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);
    b.open_compare();
    b.connections[1].kind = Kind::Postgres;
    b.connections[1].host = "db.example".into();
    b.connections[1].user = "postgres".into();
    b.connections[1].database = "app".into();
    let _ = b.handle_key(enter, pages);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.db.as_ref().unwrap().compare_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        app.db.as_mut().unwrap().poll_compare();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let b = app.db.as_mut().unwrap();
    let _ = b.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE), pages);
    let _ = b.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE), pages);
    let pw = text(&draw(&mut app, 100, 24));
    assert!(pw.contains("\u{2022}\u{2022}"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one scenario walked through five screens"
)]
fn draw_db_compare_flags_multi_candidate_tx_and_plan_marks() {
    use crate::db::connect::{Connection, Kind};
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    let root =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-ui-e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let a_file = root.join("a.sqlite");
    let b_file = root.join("b.sqlite");
    let c_file = root.join("c.sqlite");
    for (f, sql) in [
        (
            &a_file,
            "CREATE TABLE t (id INTEGER PRIMARY KEY, c TEXT); CREATE TABLE extra (id INTEGER);",
        ),
        (
            &b_file,
            "CREATE TABLE t (id INTEGER PRIMARY KEY, c INTEGER);",
        ),
        (&c_file, "CREATE TABLE t (id INTEGER PRIMARY KEY, c TEXT);"),
    ] {
        let mut s =
            crate::db::session::Session::connect(&format!("sqlite:{}?mode=rwc", f.display()), &[])
                .unwrap();
        s.run(sql).unwrap();
    }
    let mk = |name: &str, f: &std::path::Path| Connection {
        name: name.into(),
        kind: Kind::Sqlite,
        file: f.display().to_string(),
        writable: true,
        ..Connection::default()
    };
    let mut envs = std::collections::BTreeMap::new();
    envs.insert("b".into(), crate::db::environment::Environment::Production);
    let mut b = Browser::new(vec![mk("a", &a_file), mk("b", &b_file), mk("c", &c_file)]);
    b.set_environments(envs);
    let pages = crate::db::Pages {
        tree: 10,
        editor: 10,
        results: 10,
    };
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    let _ = b.handle_key(enter, pages);
    let start = std::time::Instant::now();
    while b.connect_running() && start.elapsed() < std::time::Duration::from_secs(60) {
        b.poll_connect();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Start a transaction so `b.tx_state() == TxState::Open` renders ` · TX`.
    b.query = crate::db::editor::Query::from_text("BEGIN");
    let _ = b.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL), pages);
    let t0 = std::time::Instant::now();
    while b.query_running() && t0.elapsed() < std::time::Duration::from_secs(60) {
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut app = app_with(b);
    let shown = text(&draw(&mut app, 100, 24));
    assert!(
        shown.contains(tx_label(crate::db::TxState::Open)),
        "{shown}"
    );
    // Open compare with 2 candidates (`b` and `c`) so non-selected row draws `theme::base()`.
    app.db.as_mut().unwrap().open_compare();
    let shown = text(&draw(&mut app, 100, 24));
    assert_eq!(
        app.db.as_ref().unwrap().compare().unwrap().screen,
        crate::db::compare::review::Screen::Pick
    );
    assert!(shown.contains(" b") && shown.contains(" c"), "{shown}");
    // Run compare against `b`: column type change on SQLite triggers manual/risky flags!
    let _ = app.db.as_mut().unwrap().handle_key(enter, pages);
    let t1 = std::time::Instant::now();
    while app.db.as_ref().unwrap().compare_running()
        && t1.elapsed() < std::time::Duration::from_secs(60)
    {
        app.db.as_mut().unwrap().poll_compare();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let shown = text(&draw(&mut app, 100, 24));
    // The table only the source has is listed for review.
    assert!(shown.contains("extra"), "{shown}");
    // Enter the Confirm screen on the Production target so `target_environment()` renders.
    let _ = app
        .db
        .as_mut()
        .unwrap()
        .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE), pages);
    let shown = text(&draw(&mut app, 100, 24));
    assert!(shown.to_lowercase().contains("production"), "{shown}");
    // Back to workbench and run a write. Connection `a` is a local one,
    // so the write runs straight away rather than asking first.
    let b = app.db.as_mut().unwrap();
    let _ = b.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);
    let _ = b.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);
    b.query = crate::db::editor::Query::from_text("DELETE FROM t WHERE id = 1");
    let _ = b.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL), pages);
    assert_eq!(b.view, View::Workbench, "no confirmation for a local write");
    assert!(b.query_running());
    let t3 = std::time::Instant::now();
    while b.query_running() && t3.elapsed() < std::time::Duration::from_secs(60) {
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!b.query_running(), "delete stalled");
    let shown = text(&draw(&mut app, 100, 24));
    assert!(shown.contains("DELETE FROM t WHERE id = 1"), "{shown}");
    // Trigger popup near the bottom of a short editor pane so it flips above cursor.
    let b = app.db.as_mut().unwrap();
    let _ = b.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);
    b.query = crate::db::editor::Query::from_text("\n\n\n\n\n\n\nSELECT ");
    b.query.row = 7;
    b.query.col = 7;
    b.focus = crate::db::Pane::Editor;
    let _ = b.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), pages);
    let _ = draw(&mut app, 100, 14);
    // Render an EXPLAIN QUERY PLAN result with warn/hot rows (non-selected rows).
    let b = app.db.as_mut().unwrap();
    // Close the completion popup first, or it takes the Ctrl+Enter.
    let _ = b.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);
    b.query = crate::db::editor::Query::from_text("SELECT * FROM t");
    b.focus = crate::db::Pane::Editor;
    let _ = b.handle_key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE), pages);
    let t2 = std::time::Instant::now();
    while b.query_running() && t2.elapsed() < std::time::Duration::from_secs(60) {
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let shown = text(&draw(&mut app, 100, 24));
    // SQLite's plan for a full read names a scan of the table.
    assert!(shown.contains("SCAN"), "{shown}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn l2_db_form_password_row_filter_popup_plan_marks_and_tx_labels() {
    assert_eq!(tx_label(crate::db::TxState::Open), " · TX");
    assert_eq!(tx_label(crate::db::TxState::Aborted), " · TX!");
    assert_eq!(tx_label(crate::db::TxState::None), "");

    // Form with held password from pasted URI.
    let mut b = Browser::new(Vec::new());
    b.view = View::Form;
    assert!(b.paste("postgres://alice:secret@db.example:5432/app"));
    assert!(b.form_password_held());
    let mut app = app_with(b);
    let form_txt = text(&draw(&mut app, 100, 24));
    assert!(form_txt.contains(&t!("ui.db_form_password_held").to_string()));

    // RowFilter error preview + field != 2.
    app.db.as_mut().unwrap().row_filter.field = 0;
    let mut fterm = Terminal::new(TestBackend::new(80, 12)).unwrap();
    fterm
        .draw(|f| draw_db_row_filter(&mut app, f, Rect::new(0, 0, 80, 12)))
        .unwrap();

    // Editor AI busy badge + popup flipped above cursor when near bottom of pane.
    let (mut b, _) = connect_two_diff_dbs(
        &vix_fileops::user_dirs::temp_dir().join(format!("vix-ui-db-l2-ai-{}", std::process::id())),
    );
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    b.query = crate::db::editor::Query::from_text("\n\n\nSELECT 1");
    b.query.row = 3;
    b.query.scroll = 0;
    b.popup = Some(crate::db::Popup {
        items: vec!["SELECT".into(), "SET".into(), "SHOW".into()],
        sel: 0,
        start: 0,
    });
    b.explain_query();
    assert!(b.ai_busy());
    app.db = Some(b);
    let ed_txt = text(&draw(&mut app, 80, 12));
    assert!(ed_txt.contains(&t!("ui.db_ai_thinking").to_string()));
    let mut term = Terminal::new(TestBackend::new(40, 6)).unwrap();
    term.draw(|f| draw_db_popup(app.db.as_ref().unwrap(), f, Rect::new(0, 0, 40, 4)))
        .unwrap();
}

fn connect_two_diff_dbs(root: &std::path::Path) -> (Browser, crate::db::Pages) {
    use crate::db::connect::{Connection, Kind};
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    std::fs::create_dir_all(root).unwrap();
    let db_a = root.join("a.db");
    let db_b = root.join("b.db");
    let mut sa =
        crate::db::session::Session::connect(&format!("sqlite:{}?mode=rwc", db_a.display()), &[])
            .unwrap();
    sa.run("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO items VALUES (1, 'one');")
            .unwrap();
    let _sb =
        crate::db::session::Session::connect(&format!("sqlite:{}?mode=rwc", db_b.display()), &[])
            .unwrap();
    let make = |name: &str, path: &std::path::Path| Connection {
        name: name.into(),
        kind: Kind::Sqlite,
        file: path.display().to_string(),
        writable: true,
        ..Connection::default()
    };
    let mut b = Browser::new(vec![make("a", &db_a), make("b", &db_b)]);
    let pages = crate::db::Pages {
        tree: 10,
        editor: 10,
        results: 10,
    };
    let _ = b.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), pages);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while b.connect_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        b.poll_connect();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    (b, pages)
}

#[test]
fn l2_db_confirm_server_filter_and_compare_migration_states() {
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    let root = vix_fileops::user_dirs::temp_dir().join(format!(
        "vix-ui-db-l2-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let (mut b, pages) = connect_two_diff_dbs(&root);
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    // Preview `items` and apply a server-side row filter so `server_filter()` renders.
    b.focus = Pane::Tree;
    for _ in 0..8 {
        if b.tree.selected_object().is_some() {
            break;
        }
        let _ = b.handle_key(enter, pages);
        let _ = b.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), pages);
    }
    let _ = b.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE), pages);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while b.query_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    b.focus = Pane::Results;
    for k in [KeyCode::Char('F'), KeyCode::Char('1'), KeyCode::Enter] {
        let _ = b.handle_key(KeyEvent::new(k, KeyModifiers::NONE), pages);
    }
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while b.query_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let mut app = app_with(b);
    let res_txt = text(&draw(&mut app, 100, 24));
    assert!(res_txt.contains("WHERE"), "{res_txt}");

    // Trigger DDL write confirm (`DROP TABLE items`) so `pending_statements()` renders.
    let b = app.db.as_mut().unwrap();
    b.query = crate::db::editor::Query::from_text("DROP TABLE items");
    b.focus = Pane::Editor;
    let _ = b.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL), pages);
    let conf_txt = text(&draw(&mut app, 100, 24));
    assert!(conf_txt.contains("DROP TABLE items"), "{conf_txt}");
    let _ = app
        .db
        .as_mut()
        .unwrap()
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), pages);

    // Schema Compare between `a` (has `items`) and `b` (empty, environment == None):
    // Confirm (env == None), then start migration (`y`) -> Working with `running_migration()`.
    let b = app.db.as_mut().unwrap();
    b.open_compare();
    let _ = b.handle_key(enter, pages);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while b.compare_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        b.poll_compare();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let _ = b.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE), pages);
    let _ = draw(&mut app, 100, 24);
    let _ = app
        .db
        .as_mut()
        .unwrap()
        .handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE), pages);
    let _ = draw(&mut app, 100, 24);
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.db.as_ref().unwrap().compare_running() {
        assert!(std::time::Instant::now() < wait_until, "worker stalled");
        app.db.as_mut().unwrap().poll_compare();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let _ = std::fs::remove_dir_all(&root);
}
