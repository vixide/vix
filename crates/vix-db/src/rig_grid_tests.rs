//! Run RIG, T1163-T1165 and T1173: what the grid may edit, what Apply does to
//! a transaction, what the transaction state says, and what `EXPLAIN ANALYZE`
//! leaves behind.

use vix_input::KeyCode;

use crate::test_support::{family, file_workbench, press, preview, typed};
use crate::{Browser, Outcome, Pages, Pane, TxState, View, catalog, connect, editor};

/// Drive the running statement (and any reconnect) to its end.
fn drain(b: &mut Browser) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while b.query_running() || b.reconnect_running() || b.connect_running() {
        b.poll_query();
        b.poll_reconnect();
        b.poll_connect();
        assert!(std::time::Instant::now() < deadline, "async work stalled");
        std::thread::yield_now();
    }
}

fn run(b: &mut Browser, sql: &str) {
    b.focus = Pane::Editor;
    b.query = editor::Query::from_text(sql);
    press(b, KeyCode::F(5));
}

fn query(b: &mut Browser, sql: &str) -> Vec<Vec<String>> {
    b.session
        .as_mut()
        .expect("a session")
        .run(sql)
        .expect("query")
        .1
}

/// Stage an edit of `column` in the first row of the preview.
fn stage_edit(b: &mut Browser, column: usize) {
    b.focus = Pane::Results;
    b.grid.cur_col = column;
    press(b, KeyCode::Char('i'));
    typed(b, "x");
    press(b, KeyCode::Enter);
    assert!(b.has_staged_changes(), "{:?}", b.message);
}

/// The first row's id overflows on the second: rows arrive, then an error.
const FAILS_AFTER_ROWS: &str =
    "SELECT CASE id WHEN 2 THEN abs(-9223372036854775808) ELSE id END FROM parent";

// --- T1163 -----------------------------------------------------------------

#[test]
fn a_query_that_fails_after_its_first_rows_is_not_editable() {
    let mut b = family(true);
    preview(&mut b, "parent");
    assert!(b.editable());
    run(&mut b, FAILS_AFTER_ROWS);
    drain(&mut b);
    assert!(b.last_error.is_some(), "the fixture fails: {:?}", b.message);
    assert_ne!(b.grid.headers, ["id", "name"], "the rows replaced the grid");
    assert!(!b.editable());
    assert_eq!(b.pk_cols, Vec::<String>::new());
}

#[test]
fn a_cancelled_query_is_not_editable() {
    let mut b = family(true);
    preview(&mut b, "parent");
    run(&mut b, "SELECT 1");
    b.cancel_query();
    drain(&mut b);
    assert!(!b.editable());
    assert_eq!(b.pk_cols, Vec::<String>::new());
}

#[test]
fn running_a_statement_with_staged_changes_asks_first() {
    let mut b = family(true);
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    run(&mut b, "SELECT 1");
    assert!(!b.query_running(), "nothing is sent before the answer");
    press(&mut b, KeyCode::Enter);
    assert!(!b.query_running(), "Enter stays");
    assert!(b.has_staged_changes());
    run(&mut b, "SELECT 1");
    press(&mut b, KeyCode::Char('y'));
    drain(&mut b);
    assert!(!b.has_staged_changes());
    assert!(!b.editable());
    assert_eq!(b.grid.rows, [["1"]]);
}

#[test]
fn another_preview_with_staged_changes_asks_first() {
    let mut b = family(true);
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    b.focus = Pane::Tree;
    crate::test_support::select_table(&mut b, "child");
    press(&mut b, KeyCode::Char('p'));
    assert_eq!(b.grid.headers, ["id", "name"]);
    assert!(b.has_staged_changes());
    press(&mut b, KeyCode::Char('y'));
    assert_eq!(b.grid.headers, ["id", "parent_id", "status"]);
    assert!(!b.has_staged_changes() && b.editable());
}

/// A workbench on a file database, with a second saved connection.
fn two_connections(name: &str) -> (Browser, std::path::PathBuf) {
    let (mut b, dir) = file_workbench(
        name,
        true,
        &[
            "CREATE TABLE parent (id INTEGER PRIMARY KEY, name TEXT)",
            "INSERT INTO parent VALUES (1,'a')",
        ],
    );
    let file = dir.join("other.sqlite").display().to_string();
    drop(crate::session::Session::connect(&catalog::sqlite_url(&file, "rwc"), &[]).expect("seed"));
    b.connections.push(connect::Connection {
        name: "other".into(),
        kind: connect::Kind::Sqlite,
        file,
        writable: true,
        ..connect::Connection::default()
    });
    (b, dir)
}

#[test]
fn changing_the_connection_drops_the_edit_target_and_asks_first() {
    let (mut b, dir) = two_connections("rig-switch");
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    b.view = View::Connections;
    b.sel = 1;
    press(&mut b, KeyCode::Enter);
    assert!(!b.connect_running(), "asks before connecting");
    press(&mut b, KeyCode::Char('y'));
    drain(&mut b);
    assert_eq!(b.conn.as_ref().map(|c| c.name.as_str()), Some("other"));
    assert!(!b.editable() && !b.has_staged_changes() && b.pk_cols.is_empty());
    assert!(b.grid.rows.is_empty(), "the other database's rows are gone");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_with_staged_changes_asks_first() {
    let mut b = family(true);
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    b.view = View::Connections;
    let q = crate::test_support::key(KeyCode::Char('q'));
    assert_eq!(b.handle_key(q, Pages::default()), Outcome::Consumed);
    let y = crate::test_support::key(KeyCode::Char('y'));
    assert_eq!(b.handle_key(y, Pages::default()), Outcome::Close);
}

#[test]
fn an_assistant_reply_leaves_staged_changes_alone() {
    let mut b = family(true);
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    b.apply_ai_reply("SELECT 1");
    assert!(b.has_staged_changes());
    assert_eq!(b.grid.headers, ["id", "name"], "no plan replaced the grid");
    assert_eq!(b.query.text(), "SELECT 1");
    assert_eq!(b.message, Some(t!("msg.db_ai_staged").to_string()));
}

// --- T1164 -----------------------------------------------------------------

#[test]
fn apply_inside_a_transaction_commits_nothing() {
    let mut b = family(true);
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    b.begin_tx();
    let sent = b.log.entries.len();
    b.commit_edits();
    assert!(!b.has_staged_changes(), "{:?}", b.message);
    assert_eq!(b.tx_state(), TxState::Open);
    assert!(
        !b.log
            .entries
            .iter()
            .take(b.log.entries.len() - sent)
            .any(|e| {
                let sql = e.sql.to_ascii_uppercase();
                sql.starts_with("BEGIN") || sql.starts_with("COMMIT")
            }),
        "no BEGIN or COMMIT inside the user's transaction"
    );
    assert_eq!(
        query(&mut b, "SELECT name FROM parent WHERE id = 1"),
        [["alphax"]]
    );
    b.rollback_tx();
    assert_eq!(
        query(&mut b, "SELECT name FROM parent WHERE id = 1"),
        [["alpha"]]
    );
}

#[test]
fn a_failed_apply_inside_a_transaction_keeps_the_users_own_work() {
    let mut b = family(true);
    preview(&mut b, "parent");
    b.begin_tx();
    b.session
        .as_mut()
        .unwrap()
        .run("INSERT INTO parent VALUES (3,'gamma')")
        .unwrap();
    stage_edit(&mut b, 0);
    b.edits.insert((0, 0), ("1".into(), "2".into()));
    b.commit_edits();
    assert!(b.has_staged_changes(), "the duplicate key fails");
    assert_eq!(b.tx_state(), TxState::Open);
    assert_eq!(query(&mut b, "SELECT count(*) FROM parent"), [["3"]]);
    b.rollback_tx();
}

#[test]
fn a_delete_of_a_changed_row_is_a_conflict() {
    let mut b = family(true);
    preview(&mut b, "child");
    press(&mut b, KeyCode::Char('d'));
    query(&mut b, "UPDATE child SET status = 'done' WHERE id = 10");
    press(&mut b, KeyCode::Char('W'));
    assert!(b.has_staged_changes(), "{:?}", b.message);
    assert_eq!(query(&mut b, "SELECT count(*) FROM child"), [["2"]]);
}

#[test]
fn the_conflict_check_runs_after_the_production_confirmation() {
    let mut b = family(true);
    b.environments
        .insert("mem".into(), connect::Environment::Production);
    preview(&mut b, "parent");
    stage_edit(&mut b, 1);
    press(&mut b, KeyCode::Char('W'));
    assert_eq!(b.view, View::Confirm);
    query(&mut b, "UPDATE parent SET name = 'theirs' WHERE id = 1");
    press(&mut b, KeyCode::Char('y'));
    assert!(b.has_staged_changes(), "{:?}", b.message);
    assert_eq!(
        query(&mut b, "SELECT name FROM parent WHERE id = 1"),
        [["theirs"]]
    );
}

// --- T1165 -----------------------------------------------------------------

#[test]
fn a_leading_comment_does_not_hide_begin() {
    let mut b = family(true);
    run(&mut b, "-- new work\nBEGIN");
    drain(&mut b);
    assert_eq!(b.tx_state(), TxState::Open);
    b.rollback_tx();
}

#[test]
fn end_closes_the_transaction() {
    let mut b = family(true);
    b.begin_tx();
    run(&mut b, "END");
    drain(&mut b);
    assert_eq!(b.tx_state(), TxState::None);
}

/// The workbench on the in-memory database, claiming to be `kind`, so the
/// client's reading of that engine's statements can be checked.
fn claiming(kind: connect::Kind) -> Browser {
    let mut b = family(true);
    b.conn.as_mut().unwrap().kind = kind;
    b
}

#[test]
fn statements_that_open_no_transaction_or_end_one_are_read_as_such() {
    let mut b = claiming(connect::Kind::Mysql);
    b.note_tx("START REPLICA", true);
    assert_eq!(b.tx_state(), TxState::None);
    for ends in [
        "CREATE TABLE x (a INT)",
        "alter table x add b int",
        "DROP TABLE x",
        "TRUNCATE x",
        "GRANT SELECT ON x TO y",
        "LOCK TABLES x READ",
        "START REPLICA",
    ] {
        b.note_tx("BEGIN", true);
        assert_eq!(b.tx_state(), TxState::Open);
        b.note_tx(ends, true);
        assert_eq!(b.tx_state(), TxState::None, "{ends}");
    }
    let mut b = claiming(connect::Kind::Postgres);
    for ends in [
        "end transaction",
        "ABORT",
        "/* x */ commit work",
        "PREPARE TRANSACTION 'a'",
    ] {
        b.note_tx("BEGIN", true);
        b.note_tx(ends, true);
        assert_eq!(b.tx_state(), TxState::None, "{ends}");
    }
    for keeps in [
        "ROLLBACK TO SAVEPOINT s",
        "rollback work to s",
        "COMMIT AND CHAIN",
        "ROLLBACK PREPARED 'a'",
        "CREATE TABLE x (a INT)",
    ] {
        b.note_tx("BEGIN", true);
        b.note_tx(keeps, true);
        assert_eq!(b.tx_state(), TxState::Open, "{keeps}");
    }
}

#[test]
fn mysql_without_autocommit_opens_a_transaction_by_itself() {
    let mut b = claiming(connect::Kind::Mysql);
    b.note_tx("SET @@session.autocommit = 0", true);
    assert_eq!(b.tx_state(), TxState::None);
    b.note_tx("INSERT INTO x VALUES (1)", true);
    assert_eq!(b.tx_state(), TxState::Open);
    b.note_tx("COMMIT", true);
    assert_eq!(b.tx_state(), TxState::None);
    b.note_tx("SELECT 1", true);
    // Turning it back on commits.
    b.note_tx("SET autocommit = ON", true);
    assert_eq!(b.tx_state(), TxState::None);
    b.note_tx("INSERT INTO x VALUES (1)", true);
    assert_eq!(b.tx_state(), TxState::None);
}

#[test]
fn engines_that_may_read_a_statement_two_ways_leave_it_unknown() {
    let mut b = claiming(connect::Kind::Mysql);
    // A comment to one server version, a `COMMIT` to another.
    b.note_tx("BEGIN", true);
    b.note_tx("SELECT 1 /*!99999 ; COMMIT */", true);
    assert!(b.tx_unknown());
}

#[test]
fn a_write_asks_when_the_transaction_state_is_unknown() {
    let mut b = claiming(connect::Kind::Mysql);
    b.note_tx("BEGIN", true);
    b.note_tx("CALL tidy()", true);
    run(&mut b, "INSERT INTO parent VALUES (3,'c')");
    assert_eq!(b.view, View::Confirm);
}

#[test]
fn closing_with_an_open_transaction_offers_commit_rollback_or_stay() {
    for (answer, rows) in [('c', "3"), ('r', "2")] {
        let mut b = family(true);
        b.begin_tx();
        query(&mut b, "INSERT INTO parent VALUES (3,'c')");
        b.view = View::Connections;
        let q = crate::test_support::key(KeyCode::Char('q'));
        assert_eq!(b.handle_key(q, Pages::default()), Outcome::Consumed);
        let stay = crate::test_support::key(KeyCode::Esc);
        assert_eq!(b.handle_key(stay, Pages::default()), Outcome::Consumed);
        assert_eq!(b.tx_state(), TxState::Open);
        assert_eq!(b.handle_key(q, Pages::default()), Outcome::Consumed);
        let key = crate::test_support::key(KeyCode::Char(answer));
        assert_eq!(b.handle_key(key, Pages::default()), Outcome::Close);
        assert_eq!(query(&mut b, "SELECT count(*) FROM parent"), [[rows]]);
    }
}

#[test]
fn changing_the_connection_with_an_open_transaction_asks() {
    let (mut b, dir) = two_connections("rig-tx-switch");
    b.begin_tx();
    b.view = View::Connections;
    b.sel = 1;
    press(&mut b, KeyCode::Enter);
    assert!(!b.connect_running(), "asks before connecting");
    press(&mut b, KeyCode::Char('r'));
    drain(&mut b);
    assert_eq!(b.conn.as_ref().map(|c| c.name.as_str()), Some("other"));
    assert_eq!(b.tx_state(), TxState::None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The connect runs in the background, and the user can go back to the old
/// session meanwhile.
#[test]
fn a_transaction_opened_while_connecting_is_asked_about() {
    for (answer, name, tx) in [('s', "file", TxState::Open), ('r', "other", TxState::None)] {
        let (mut b, dir) = two_connections("rig-tx-late");
        b.view = View::Connections;
        b.sel = 1;
        press(&mut b, KeyCode::Enter);
        assert!(b.connect_running());
        b.begin_tx();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while b.connect_running() && b.question().is_none() {
            b.poll_connect();
            assert!(std::time::Instant::now() < deadline, "async work stalled");
            std::thread::yield_now();
        }
        assert!(b.question().is_some(), "asks before replacing the session");
        assert_eq!(b.tx_state(), TxState::Open);
        press(&mut b, KeyCode::Char(answer));
        drain(&mut b);
        assert_eq!(b.conn.as_ref().map(|c| c.name.as_str()), Some(name));
        assert_eq!(b.tx_state(), tx, "{answer}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// --- T1173 -----------------------------------------------------------------

/// The statements sent while running `EXPLAIN ANALYZE` of a `DELETE` on a
/// connection claiming to be `MySQL`, oldest first.
fn explain_analyze(b: &mut Browser) -> Vec<String> {
    let before = b.log.entries.len();
    b.focus = Pane::Editor;
    b.query = editor::Query::from_text("DELETE FROM child");
    b.explain(true);
    press(b, KeyCode::Char('y'));
    drain(b);
    let new = b.log.entries.len() - before;
    b.log
        .entries
        .iter()
        .take(new)
        .rev()
        .map(|e| e.sql.clone())
        .collect()
}

#[test]
fn explain_analyze_runs_inside_a_transaction_that_is_rolled_back() {
    let mut b = claiming(connect::Kind::Mysql);
    let sent = explain_analyze(&mut b);
    assert_eq!(
        sent,
        ["BEGIN", "EXPLAIN ANALYZE DELETE FROM child;", "ROLLBACK"]
    );
    assert_eq!(b.tx_state(), TxState::None);
}

#[test]
fn explain_analyze_inside_the_users_transaction_rolls_back_only_itself() {
    let mut b = claiming(connect::Kind::Mysql);
    b.begin_tx();
    let sent = explain_analyze(&mut b);
    assert_eq!(
        sent,
        [
            "SAVEPOINT vix_explain",
            "EXPLAIN ANALYZE DELETE FROM child;",
            "ROLLBACK TO SAVEPOINT vix_explain",
            "RELEASE SAVEPOINT vix_explain"
        ]
    );
    assert_eq!(b.tx_state(), TxState::Open);
    b.rollback_tx();
}
