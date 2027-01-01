//! Tests of the parent module, kept in a file of their own (T995).

use super::*;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn browser() -> Browser {
    Browser::new(vec![connect::Connection {
        name: "app".into(),
        kind: connect::Kind::Sqlite,
        file: "/tmp/app.db".into(),
        ..connect::Connection::default()
    }])
}

/// Wait for a background connect/reconnect (Run H, T531/T532) to
/// resolve, so a test can observe its outcome synchronously, as a real
/// event loop would.
fn wait_for_connect(b: &mut Browser) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while b.connect_running() || b.reconnect_running() {
        b.poll_connect();
        b.poll_reconnect();
        assert!(
            std::time::Instant::now() < deadline,
            "connect/reconnect did not finish within 5s"
        );
        std::thread::yield_now();
    }
}

#[test]
fn a_postgres_plan_replaces_the_grid_with_its_tree_and_others_stay_text() {
    let yaml = "- Plan: \n    Node Type: \"Seq Scan\"\n    Relation Name: \"users\"\n    \
                    Total Cost: 1.1\n    Plan Rows: 1\n    Actual Total Time: 0.2\n    \
                    Actual Rows: 40\n    Actual Loops: 1\n  Planning Time: 0.1\n  \
                    Execution Time: 0.3";
    let mut b = browser();
    b.grid
        .set(vec!["QUERY PLAN".into()], vec![vec![yaml.into()]]);
    let plan = b.show_plan_tree(connect::Kind::Postgres).expect("parses");
    assert_eq!(plan.nodes.len(), 1);
    assert_eq!(b.grid.rows.len(), 1);
    assert_eq!(b.grid.rows[0][0], "Seq Scan on users");
    assert_eq!(b.grid.headers.len(), b.grid.rows[0].len());
    let marks = b.plan_marks().expect("the grid holds the plan tree");
    assert!(marks[0].hot && marks[0].warn, "100% and 40× off");
    // The plan-doctor full-scan hint still sees the tree's titles.
    assert!(catalog::scan_insight(connect::Kind::Postgres, &b.grid.rows));

    // A text plan (any other engine, or unparsable text) is left alone.
    let text = vec![vec!["SCAN users".to_string()]];
    b.grid.set(vec!["detail".into()], text.clone());
    assert!(b.show_plan_tree(connect::Kind::Sqlite).is_none());
    assert!(b.show_plan_tree(connect::Kind::Postgres).is_none());
    assert_eq!(b.grid.rows, text);
    assert_eq!(b.plan_marks(), None, "the marks left with the plan rows");
}

#[test]
fn add_edit_delete_manage_the_connection_list() {
    let mut b = browser();
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    assert_eq!(b.view, View::Form);
    for c in "prod".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.view, View::Connections);
    assert_eq!(b.connections.len(), 2);
    assert_eq!(b.connections[1].name, "prod");
    assert!(
        b.take_dirty_connections().is_some(),
        "host is told to persist"
    );
    assert!(
        b.take_dirty_connections().is_none(),
        "flag clears after take"
    );
    b.sel = 1;
    b.handle_key(key(KeyCode::Char('d')), Pages::default());
    assert_eq!(b.connections.len(), 1);
}

#[test]
fn form_requires_a_name_and_esc_cancels() {
    let mut b = browser();
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.view, View::Form, "nameless connection is rejected");
    assert!(b.message.is_some());
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(b.view, View::Connections);
    assert_eq!(b.connections.len(), 1, "cancel adds nothing");
}

#[test]
fn kind_row_cycles_with_space() {
    let mut b = browser();
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    b.handle_key(key(KeyCode::Down), Pages::default()); // to the kind row
    b.handle_key(key(KeyCode::Char(' ')), Pages::default());
    assert_eq!(b.form.kind, connect::Kind::Postgres);
}

#[test]
fn password_prompt_gates_server_connections() {
    let mut b = Browser::new(vec![connect::Connection {
        name: "pg".into(),
        kind: connect::Kind::Postgres,
        ..connect::Connection::default()
    }]);
    b.handle_key(key(KeyCode::Enter), Pages::default());
    // The credential waterfall (password_command, then the keyring) now
    // runs in the background (T531); wait for it.
    wait_for_connect(&mut b);
    assert_eq!(
        b.view,
        View::Password,
        "server engines prompt for a password"
    );
    for c in "pw".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    assert_eq!(b.password, "pw");
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(b.view, View::Connections);
    assert!(b.password.is_empty(), "cancel wipes the typed password");
}

#[test]
fn workbench_tab_cycles_focus_and_esc_returns_to_connections() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    b.handle_key(key(KeyCode::Tab), Pages::default());
    assert_eq!(b.focus, Pane::Results);
    b.handle_key(key(KeyCode::BackTab), Pages::default());
    assert_eq!(b.focus, Pane::Editor);
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(b.view, View::Connections);
}

#[test]
fn typing_pops_up_completions_and_tab_accepts() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    b.completer
        .set_schema(vec!["users".into()], vec![("users".into(), "name".into())]);
    for c in "select us".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    let popup = b.popup.as_ref().expect("popup after a 2-char prefix");
    assert!(popup.items.contains(&"users".to_string()));
    b.handle_key(key(KeyCode::Tab), Pages::default());
    assert!(b.popup.is_none());
    assert_eq!(b.query.text(), "select users");
    // Tab with no popup cycles focus instead.
    b.handle_key(key(KeyCode::Tab), Pages::default());
    assert_eq!(b.focus, Pane::Results);
}

#[test]
fn results_filter_captures_typing_until_enter() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Results;
    b.grid.set(
        vec!["name".into()],
        vec![vec!["ada".into()], vec!["grace".into()]],
    );
    b.handle_key(key(KeyCode::Char('/')), Pages::default());
    for c in "gra".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    assert_eq!(b.grid.filtered(), vec![1]);
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert!(!b.grid.filtering);
}

#[test]
fn write_statement_asks_for_confirmation_and_esc_cancels() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    b.write_enabled = true; // writes are gated behind read-only by default
    for c in "drop table users".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::F(5)), Pages::default());
    assert_eq!(b.view, View::Confirm, "write statements are gated");
    assert!(b.pending_summary().unwrap().contains("drop table users"));
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(b.view, View::Workbench);
    assert!(
        b.pending_summary().is_none(),
        "cancel clears the pending run"
    );
}

#[test]
fn read_only_default_refuses_writes_until_toggled() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    assert!(!b.write_enabled(), "a session starts read-only");
    for c in "delete from users".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::F(5)), Pages::default());
    assert_eq!(b.view, View::Workbench, "a write is refused, not confirmed");
    assert!(b.pending_summary().is_none(), "nothing is queued to run");
    assert_eq!(b.message.as_deref(), Some(&*t!("msg.db_read_only")));
}

#[test]
fn access_row_toggles_writable_with_space() {
    let mut b = browser();
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    for _ in 0..FORM_WRITABLE {
        b.handle_key(key(KeyCode::Down), Pages::default()); // walk to the access row
    }
    assert_eq!(b.form.sel, FORM_WRITABLE);
    assert!(!b.form.writable, "new connections are read-only");
    b.handle_key(key(KeyCode::Char(' ')), Pages::default());
    assert!(b.form.writable, "space flips the access row to read-write");
    assert!(
        b.form.to_connection().writable,
        "the toggle carries into the connection"
    );
}

#[test]
fn history_and_saved_lists_insert_and_delete() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    b.history.push("select 42");
    b.handle_key(
        KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::History);
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.view, View::Workbench);
    assert_eq!(
        b.query.text(),
        "select 42",
        "history entry lands in the editor"
    );
    // Save it under a name, then find and delete it in the saved list.
    b.handle_key(
        KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::SaveName);
    for c in "answer".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.saved.queries.len(), 1);
    assert!(b.take_dirty_saved().is_some());
    b.handle_key(
        KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::Saved);
    b.handle_key(key(KeyCode::Char('d')), Pages::default());
    assert_eq!(b.saved.queries, [] as [store::SavedQuery; 0]);
}

#[test]
fn inserting_into_a_nonempty_buffer_appends_a_statement() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    for c in "select 1".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.history.push("select 2");
    b.open_history();
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.query.text(), "select 1;\nselect 2");
}

#[test]
fn parameterized_query_history_stores_template_not_secret() {
    let mut b = browser();
    // A real in-memory session so the query actually runs and finalizes.
    b.session = Some(session::Session::connect("sqlite::memory:", &[]).expect("memory db"));
    b.view = View::Params;
    b.params = Some(ParamPrompt {
        sql: "SELECT :secret AS x".into(),
        names: vec!["secret".into()],
        values: vec![],
        input: String::new(),
    });
    // Type the secret value, then Enter runs the substituted statement.
    for c in "hunter2".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::Enter), Pages::default());
    // Drive the async query to completion.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while b.pending_query.is_some() && std::time::Instant::now() < deadline {
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        b.pending_query.is_none(),
        "query never finished: {:?}",
        b.message
    );
    let entry = b
        .history
        .entries
        .first()
        .expect("a history entry was recorded");
    assert_eq!(
        entry, "SELECT :secret AS x",
        "history must store the placeholder template"
    );
    assert!(
        !entry.contains("hunter2"),
        "the prompted secret must never reach persisted history: {entry:?}"
    );
}

#[test]
fn readonly_rejected_param_write_does_not_corrupt_later_history() {
    let mut b = browser();
    b.session = Some(session::Session::connect("sqlite::memory:", &[]).expect("memory db"));
    b.write_enabled = false; // read-only: a write is rejected before running

    // Attempt a parameterized WRITE; it is rejected and must NOT leave its
    // template staged for the next query.
    b.view = View::Params;
    b.params = Some(ParamPrompt {
        sql: "UPDATE t SET x = :v".into(),
        names: vec!["v".into()],
        values: vec![],
        input: String::new(),
    });
    for c in "sekret".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert!(b.pending_query.is_none(), "read-only write must not run");

    // Now run a plain parameterized READ to completion.
    b.view = View::Params;
    b.params = Some(ParamPrompt {
        sql: "SELECT :n AS n".into(),
        names: vec!["n".into()],
        values: vec![],
        input: String::new(),
    });
    b.handle_key(key(KeyCode::Char('1')), Pages::default());
    b.handle_key(key(KeyCode::Enter), Pages::default());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while b.pending_query.is_some() && std::time::Instant::now() < deadline {
        b.poll_query();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let entry = b.history.entries.first().expect("read query recorded");
    assert_eq!(
        entry, "SELECT :n AS n",
        "history reflects the read, not the rejected write"
    );
    assert!(
        !b.history.entries.iter().any(|e| e.contains("UPDATE")),
        "the rejected write's template leaked into history: {:?}",
        b.history.entries
    );
}

#[test]
fn tree_search_narrows_and_esc_clears() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Tree;
    b.tree = catalog::Tree::from_objects(&[
        ("main".into(), "users".into(), "table".into()),
        ("main".into(), "orders".into(), "table".into()),
    ]);
    b.handle_key(key(KeyCode::Char('/')), Pages::default());
    for c in "ord".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    let rows = b.tree.rows();
    assert!(rows.iter().any(|r| r.text == "orders"));
    assert!(!rows.iter().any(|r| r.text == "users"));
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(
        b.view,
        View::Workbench,
        "Esc clears the search, not the workbench"
    );
    assert_eq!(b.tree.filter, "");
}

#[test]
fn cell_viewer_shows_selected_cell_and_pretty_prints() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Results;
    b.grid.set(vec!["j".into()], vec![vec!["{\"a\":1}".into()]]);
    b.handle_key(key(KeyCode::Char('v')), Pages::default());
    assert_eq!(b.view, View::Cell);
    assert_eq!(b.cell_text, "{\"a\":1}");
    b.handle_key(key(KeyCode::Char('p')), Pages::default());
    assert!(b.cell_pretty);
    assert!(pretty_json(&b.cell_text).unwrap().contains("\"a\": 1"));
    assert_eq!(pretty_json("not json"), None);
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn export_dialog_cycles_formats_and_writes_a_file() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.csv");
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Results;
    b.grid
        .set(vec!["id".into()], vec![vec!["1".into()], vec!["2".into()]]);
    b.handle_key(key(KeyCode::Char('e')), Pages::default());
    assert_eq!(b.view, View::Export);
    assert_eq!(
        b.export_path, "vix-export.csv",
        "default path follows the format"
    );
    b.handle_key(key(KeyCode::Right), Pages::default());
    assert_eq!(export::FORMATS[b.export_format], export::Format::Tsv);
    b.handle_key(key(KeyCode::Left), Pages::default());
    b.export_path.clear();
    for c in path.display().to_string().chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    let written = std::fs::read_to_string(&path).unwrap();
    assert_eq!(written, "id\n1\n2\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn results_sort_and_column_keys_route_to_the_grid() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Results;
    b.grid.set(
        vec!["id".into(), "n".into()],
        vec![vec!["2".into(), "b".into()], vec!["1".into(), "a".into()]],
    );
    b.handle_key(key(KeyCode::Char('s')), Pages::default());
    assert_eq!(
        b.grid.filtered(),
        vec![1, 0],
        "sorted ascending by the id column"
    );
    b.handle_key(key(KeyCode::Right), Pages::default());
    assert_eq!(b.grid.cur_col, 1);
}

fn type_into(b: &mut Browser, text: &str) {
    for c in text.chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
}

#[test]
fn pasted_connection_string_fills_the_form_and_holds_the_password() {
    let mut b = browser();
    assert!(
        b.paste("postgres://u:pw@h/d"),
        "dropped: the list reads letters as commands"
    );
    assert_eq!(b.connections.len(), 1);
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    assert!(!b.paste("just some text"), "ordinary text is typed instead");
    assert!(b.paste("postgresql://joel:s%40cret@db.example.com:5433/orders?sslmode=require"));
    assert_eq!(b.form.kind, connect::Kind::Postgres);
    assert_eq!(
        b.form.fields[0], "orders",
        "the name defaults to the database"
    );
    assert_eq!(b.form.fields[3], "db.example.com");
    assert_eq!(b.form.fields[4], "5433");
    assert_eq!(b.form.fields[5], "joel");
    assert_eq!(b.form.fields[6], "orders");
    assert_eq!(b.form.fields[FORM_SSLMODE], "require");
    assert!(b.form_password_held());
    assert!(
        !b.form.fields.iter().any(|f| f.contains("cret")),
        "the password never lands in a field"
    );
    b.handle_key(key(KeyCode::Enter), Pages::default());
    let saved = b.connections.last().unwrap().clone();
    assert_eq!(saved.name, "orders");
    assert_eq!(
        b.held_passwords.get("orders").map(String::as_str),
        Some("s@cret")
    );
    assert!(!b.form_password_held());
    // The persisted connection has nowhere to put a password.
    let toml = format!("{saved:?}");
    assert!(!toml.contains("s@cret"), "{toml}");
}

#[test]
fn malformed_connection_string_is_reported_and_cancel_drops_the_password() {
    let mut b = browser();
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    type_into(&mut b, "keep");
    assert!(b.paste("postgres://h:99999/d"));
    assert!(b.message.is_some(), "a malformed string is reported");
    assert_eq!(b.form.fields[0], "keep", "nothing was filled");
    assert!(b.paste("host=h password=pw"));
    assert_eq!(b.form.fields[0], "keep", "a typed name is kept");
    assert!(b.form_password_held());
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert!(
        !b.form_password_held(),
        "cancel forgets the pasted password"
    );
    assert!(b.held_passwords.is_empty());
}

#[test]
fn environment_row_cycles_and_saves_by_name() {
    let mut b = browser();
    b.set_environments(std::collections::BTreeMap::new());
    assert!(b.take_dirty_environments().is_none());
    assert_eq!(b.environment_of("app"), connect::Environment::Local);
    b.handle_key(key(KeyCode::Char('e')), Pages::default());
    while b.form.sel != FORM_ENVIRONMENT {
        b.handle_key(key(KeyCode::Down), Pages::default());
    }
    for _ in 0..4 {
        b.handle_key(key(KeyCode::Char(' ')), Pages::default());
    }
    assert_eq!(b.form_environment, connect::Environment::Production);
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.environment_of("app"), connect::Environment::Production);
    let envs = b.take_dirty_environments().expect("environments changed");
    assert_eq!(envs.get("app"), Some(&connect::Environment::Production));
    assert!(
        b.take_dirty_environments().is_none(),
        "flag clears after take"
    );
    // Renaming carries the environment to the new name.
    b.handle_key(key(KeyCode::Char('e')), Pages::default());
    assert_eq!(b.form_environment, connect::Environment::Production);
    type_into(&mut b, "2");
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert_eq!(b.environment_of("app2"), connect::Environment::Production);
    assert_eq!(b.environment_of("app"), connect::Environment::Local);
    // Deleting drops it.
    b.handle_key(key(KeyCode::Char('d')), Pages::default());
    assert_eq!(
        b.take_dirty_environments(),
        Some(std::collections::BTreeMap::new())
    );
}

#[test]
fn share_row_is_off_by_default_and_saves_by_name() {
    let mut b = browser();
    b.set_mcp_shared(&std::collections::BTreeMap::from([(
        "gone".to_string(),
        false,
    )]));
    assert!(b.take_dirty_mcp_shared().is_none());
    assert!(!b.is_mcp_shared("app"));
    // A new connection starts unshared.
    b.handle_key(key(KeyCode::Char('a')), Pages::default());
    assert!(!b.form_mcp_sharing.is_shared());
    b.handle_key(key(KeyCode::Esc), Pages::default());
    // Turn sharing on for `app`.
    b.handle_key(key(KeyCode::Char('e')), Pages::default());
    while b.form.sel != FORM_MCP_SHARED {
        b.handle_key(key(KeyCode::Down), Pages::default());
    }
    b.handle_key(key(KeyCode::Char(' ')), Pages::default());
    assert!(b.form_mcp_sharing.is_shared());
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert!(b.is_mcp_shared("app"));
    let shared = b.take_dirty_mcp_shared().expect("sharing changed");
    assert_eq!(
        shared,
        std::collections::BTreeMap::from([("app".to_string(), true)])
    );
    assert!(
        b.take_dirty_mcp_shared().is_none(),
        "flag clears after take"
    );
    // Renaming carries it; deleting drops it.
    b.handle_key(key(KeyCode::Char('e')), Pages::default());
    assert!(b.form_mcp_sharing.is_shared());
    type_into(&mut b, "2");
    b.handle_key(key(KeyCode::Enter), Pages::default());
    assert!(b.is_mcp_shared("app2"));
    assert!(!b.is_mcp_shared("app"));
    b.handle_key(key(KeyCode::Char('d')), Pages::default());
    assert!(!b.is_mcp_shared("app2"));
    assert_eq!(
        b.take_dirty_mcp_shared(),
        Some(std::collections::BTreeMap::new())
    );
}

fn workbench_on(env: connect::Environment, tx: TxState) -> Browser {
    let mut b = browser();
    let mut envs = std::collections::BTreeMap::new();
    envs.insert("app".to_string(), env);
    b.set_environments(envs);
    b.conn = Some(b.connections[0].clone());
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    b.write_enabled = true;
    b.tx = tx;
    b
}

#[test]
fn production_confirms_writes_inside_a_transaction() {
    let mut b = workbench_on(connect::Environment::Production, TxState::Open);
    assert_eq!(b.active_environment(), connect::Environment::Production);
    type_into(&mut b, "update t set x = 1");
    b.handle_key(key(KeyCode::F(5)), Pages::default());
    assert_eq!(
        b.view,
        View::Confirm,
        "production asks even in a transaction"
    );
    assert_eq!(
        b.pending_statements(),
        vec!["update t set x = 1".to_string()]
    );
}

#[test]
fn local_skips_the_confirmation_in_a_transaction_but_not_for_drop() {
    let mut b = workbench_on(connect::Environment::Local, TxState::Open);
    type_into(&mut b, "drop table t");
    b.handle_key(key(KeyCode::F(5)), Pages::default());
    assert_eq!(b.view, View::Confirm, "DROP always asks");
    b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(b.pending_statements(), Vec::<String>::new());
    // A plain write inside the transaction runs without asking (it fails
    // here, with no session, which is all this test needs).
    b.query = editor::Query::default();
    type_into(&mut b, "update t set x = 1 where x = 2");
    b.handle_key(key(KeyCode::F(5)), Pages::default());
    assert_eq!(b.view, View::Workbench);
    assert_eq!(b.pending_statements(), Vec::<String>::new());
}

#[test]
fn format_chord_beautifies_the_cursor_statement() {
    let mut b = browser();
    b.view = View::Workbench;
    b.focus = Pane::Editor;
    for c in "select a from t where x=1".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    b.handle_key(
        KeyEvent::new(KeyCode::Char('F'), KeyModifiers::ALT | KeyModifiers::SHIFT),
        Pages::default(),
    );
    assert_eq!(b.query.text(), "SELECT a\nFROM t\nWHERE x = 1");
}

fn press(b: &mut Browser, code: KeyCode) {
    b.handle_key(key(code), Pages::default());
}

#[test]
fn history_and_saved_lists_navigate_load_and_delete() {
    let mut b = browser();
    b.history.push("select 1");
    b.history.push("select 2");
    b.open_history();
    press(&mut b, KeyCode::Down);
    assert_eq!(b.list_sel, 1);
    press(&mut b, KeyCode::Home);
    press(&mut b, KeyCode::End);
    press(&mut b, KeyCode::Up);
    assert_eq!(b.list_sel, 0);
    press(&mut b, KeyCode::Char('d'));
    assert_eq!(b.history.entries, ["select 1"]);
    press(&mut b, KeyCode::Char('d'));
    assert_eq!(b.history.entries.len(), 0);
    press(&mut b, KeyCode::Char('d')); // nothing left to delete
    press(&mut b, KeyCode::Char('?')); // ignored
    // With no connection there is no workbench to go back to: leaving
    // closes the browser (T925).
    let out = b.handle_key(key(KeyCode::Esc), Pages::default());
    assert_eq!(out, Outcome::Close);

    b.saved.upsert("one", "select 1");
    b.open_saved();
    press(&mut b, KeyCode::Delete);
    assert_eq!(b.saved.queries.len(), 0);
    let out = b.handle_key(key(KeyCode::Char('q')), Pages::default());
    assert_eq!(out, Outcome::Close);
}

#[test]
fn save_name_prompt_edits_requires_a_name_and_saves() {
    let mut b = browser();
    b.query = editor::Query::from_text("select 1");
    b.open_save_name();
    assert_eq!(b.view, View::SaveName);
    press(&mut b, KeyCode::Char('x'));
    press(&mut b, KeyCode::Backspace);
    press(&mut b, KeyCode::Enter);
    assert_eq!(
        b.message.as_deref(),
        Some(t!("msg.db_name_required").as_ref())
    );
    press(&mut b, KeyCode::Char('q'));
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.saved.queries[0].name, "q");
    assert_eq!(b.view, View::Workbench);
    b.open_save_name();
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn log_and_erd_viewers_scroll_and_close() {
    let mut b = browser();
    b.open_log();
    for code in [
        KeyCode::Down,
        KeyCode::Up,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Enter,
    ] {
        press(&mut b, code);
    }
    b.open_log();
    press(&mut b, KeyCode::Char('q'));
    assert_eq!(b.view, View::Workbench);

    b.cell_text = "line\n".repeat(30);
    b.view = View::Erd;
    for code in [
        KeyCode::Down,
        KeyCode::Up,
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::End,
        KeyCode::Home,
        KeyCode::Char('y'),
        KeyCode::Char('?'),
    ] {
        press(&mut b, code);
    }
    assert_eq!(b.view_scroll, 0);
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn import_prompt_needs_a_connection_and_edits_its_path() {
    let mut b = browser();
    b.open_import();
    assert_eq!(
        b.message.as_deref(),
        Some(t!("msg.db_not_connected").as_ref())
    );
    b.open_run_file();
    b.generate_erd();
    b.view = View::Import;
    press(&mut b, KeyCode::Char('a'));
    press(&mut b, KeyCode::Backspace);
    assert_eq!(b.import_path.len(), 0);
    press(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);
}

#[test]
fn the_param_prompt_names_the_placeholder_being_asked_for() {
    let mut prompt = ParamPrompt {
        names: vec!["a".into(), "b".into()],
        ..ParamPrompt::default()
    };
    assert_eq!(prompt.current(), Some("a"));
    prompt.values.push("1".into());
    assert_eq!(prompt.current(), Some("b"));
    prompt.values.push("2".into());
    assert_eq!(prompt.current(), None);
}

#[test]
fn dirty_stores_are_handed_out_once() {
    let mut b = browser();
    assert!(b.take_dirty_history().is_none());
    assert!(b.take_dirty_saved().is_none());
    b.history.push("SELECT 1");
    b.dirty.history = true;
    assert_eq!(b.take_dirty_history().unwrap().entries, ["SELECT 1"]);
    assert!(b.take_dirty_history().is_none());
    b.saved.upsert("q", "SELECT 2");
    b.dirty.saved = true;
    assert_eq!(b.take_dirty_saved().unwrap().queries.len(), 1);
    assert!(b.take_dirty_saved().is_none());
    assert_eq!(b.query_elapsed_secs(), None);
    assert!(!b.query_running());
}

#[test]
fn mcp_sharing_is_loaded_from_settings_and_reported_back_when_changed() {
    let mut b = browser();
    let mut shared = std::collections::BTreeMap::new();
    shared.insert("app".to_string(), true);
    shared.insert("off".to_string(), false);
    b.set_mcp_shared(&shared);
    assert!(b.is_mcp_shared("app"));
    assert!(!b.is_mcp_shared("off"), "false is the same as none");
    assert!(
        b.take_dirty_mcp_shared().is_none(),
        "loading is not a change"
    );
    b.mcp_shared.insert("new".into());
    let changed = b.take_dirty_mcp_shared().unwrap();
    assert_eq!(changed.get("new"), Some(&true));
    assert!(b.take_dirty_mcp_shared().is_none());
}

#[test]
fn a_pasted_connection_string_names_the_connection_and_reports_ignored_options() {
    let mut b = browser();
    b.view = View::Form;
    b.form = Form::default();
    assert!(b.paste("postgres://u@h/d?application_name=x"));
    assert_eq!(b.form.fields[0], "d", "named after the database");
    assert_eq!(b.form.fields[3], "h");
    assert!(!b.form_password_held());
    let message = b.message.clone().unwrap();
    assert!(
        message.starts_with(&t!("msg.db_dsn_filled").to_string()),
        "{message}"
    );
    assert!(message.contains("application_name"), "{message}");
    // A SQLite file names itself by its stem; a bare host by the host.
    b.form = Form::default();
    assert!(b.paste("sqlite:///tmp/orders.db"));
    assert_eq!(b.form.fields[0], "orders");
    b.form = Form::default();
    assert!(b.paste("postgres://u:pw@hostonly"));
    assert_eq!(b.form.fields[0], "hostonly");
    assert!(b.form_password_held());
    assert_eq!(
        b.message,
        Some(t!("msg.db_dsn_filled_password").to_string())
    );
    // An existing name is kept.
    b.form = Form::default();
    b.form.fields[0] = "mine".into();
    assert!(b.paste("postgres://u@h/d"));
    assert_eq!(b.form.fields[0], "mine");
    // Anything else is not a connection string.
    assert!(!b.paste("just some text"));
}

#[test]
fn default_names_prefer_database_then_file_stem_then_host() {
    assert_eq!(default_name("db", "/x/f.sqlite", "h"), "db");
    assert_eq!(default_name("", "/x/f.sqlite", "h"), "f");
    assert_eq!(default_name("", "", "h"), "h");
    assert_eq!(default_name("", "..", "h"), "..");
}

#[test]
fn ctrl_chords_open_the_ai_helpers_and_schema_compare() {
    let mut b = test_support::family(false);
    b.focus = Pane::Editor;
    for c in "select * from parent".chars() {
        b.handle_key(key(KeyCode::Char(c)), Pages::default());
    }
    test_support::ctrl(&mut b, 'o');
    assert!(b.ai_busy(), "optimize queues a request");
    b.ai_failed();
    test_support::ctrl(&mut b, 'k');
    assert!(b.ai_busy(), "explain queues a request");
    b.ai_failed();
    test_support::ctrl(&mut b, 'f');
    assert_eq!(b.message, Some(t!("msg.db_ai_no_error").to_string()));
    test_support::ctrl(&mut b, 'd');
    assert_eq!(
        b.message,
        Some(
            t!(
                "msg.db_compare_no_target",
                kind = connect::Kind::Sqlite.label()
            )
            .to_string()
        )
    );
    test_support::ctrl(&mut b, 'z');
    assert_eq!(
        b.view,
        View::Workbench,
        "an unclaimed chord changes nothing"
    );
    assert_eq!(object_triples(vec![vec!["only_one".into()]]), Vec::new());
}
