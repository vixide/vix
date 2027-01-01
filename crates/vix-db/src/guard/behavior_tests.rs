//! Tests of the parent module, kept in a file of their own (T995).

use super::{Access, access, changes_every_row};
use crate::TxState;
use crate::connect::{Environment, Kind, read_only_sql};
use crate::editor::Lexer;
use crate::test_support::{file_workbench, press};
use crate::{Browser, View, editor, mcp_share};
use vix_input::KeyCode;

const DDL: &[&str] = &[
    "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)",
    "INSERT INTO t VALUES (1, 'a'), (2, 'b')",
];

fn run(b: &mut Browser, sql: &str) {
    b.query = editor::Query::from_text(sql);
    b.execute();
    while b.query_running() {
        b.poll_query();
    }
}

fn cell(b: &mut Browser, sql: &str) -> String {
    let session = b.session.as_mut().expect("a session");
    let (_, rows) = session.run(sql).expect("a row");
    rows[0][0].clone()
}

/// The engines, in the column order of [`TABLE`]. The `match` in
/// `column` is exhaustive, so a new engine does not compile until it has a
/// column.
const ENGINES: [Kind; 3] = [Kind::Postgres, Kind::Mysql, Kind::Sqlite];

fn column(kind: Kind) -> usize {
    match kind {
        Kind::Postgres => 0,
        Kind::Mysql => 1,
        Kind::Sqlite => 2,
    }
}

const R: Access = Access::Read;
const T: Access = Access::Transaction;
const S: Access = Access::Setting;
const W: Access = Access::Write;

/// Each statement's answer per engine: `PostgreSQL`, `MySQL`, `SQLite`.
const TABLE: &[(&str, [Access; 3])] = &[
    // Reads.
    ("select * from t", [R, R, R]),
    (
        "SELECT replace(a, 'x', 'y'), deleted, updated_at FROM t",
        [R, R, R],
    ),
    (
        "select truncate(price, 2), insert(a, 1, 1, 'b') from t",
        [R, R, R],
    ),
    ("select 'drop table t; delete' -- update", [R, R, R]),
    ("(select 1) union (select 2);", [R, R, R]),
    ("with x as (select 1) select * from x", [R, R, R]),
    ("values (1), (2)", [R, R, R]),
    ("table t", [R, R, W]),
    ("show tables", [R, R, W]),
    ("describe t", [W, R, W]),
    ("explain select 1", [R, R, R]),
    ("explain delete from t", [R, R, R]),
    ("explain query plan select 1", [R, R, R]),
    ("explain analyze select 1", [R, R, R]),
    ("explain (analyze, format json) select 1", [R, R, R]),
    ("pragma table_info('t')", [W, W, R]),
    ("pragma main.query_only", [W, W, R]),
    ("-- only a comment", [R, R, R]),
    // Transaction control.
    ("begin", [T, T, T]),
    ("begin immediate", [T, T, T]),
    ("start transaction read only", [T, T, W]),
    ("commit", [T, T, T]),
    ("rollback to savepoint a", [T, T, T]),
    ("savepoint a", [T, T, T]),
    ("release savepoint a", [T, T, T]),
    ("end", [T, W, T]),
    ("abort", [T, W, W]),
    // Safe settings.
    ("set search_path = app, public", [S, W, W]),
    ("set local statement_timeout to '5s'", [S, W, W]),
    ("set time zone 'UTC'", [S, W, W]),
    ("reset search_path", [S, W, W]),
    ("set transaction isolation level serializable", [S, S, W]),
    ("set @@session.time_zone = '+00:00'", [W, S, W]),
    ("set @a = 1, sql_select_limit = 10", [W, S, W]),
    ("set names utf8mb4", [S, S, W]),
    ("use other", [W, S, W]),
    // Switching the guard off.
    ("set default_transaction_read_only = off", [W, W, W]),
    ("set transaction_read_only = off", [W, W, W]),
    ("set \"default_transaction_read_only\" = off", [W, W, W]),
    (
        "set session characteristics as transaction read write",
        [W, W, W],
    ),
    ("set transaction read write", [W, W, W]),
    ("set session transaction read write", [W, W, W]),
    ("set @@transaction_read_only = 0", [W, W, W]),
    ("set @a = 1, @@global.read_only = 0", [W, W, W]),
    ("set time_zone = 'x', transaction_read_only = 0", [W, W, W]),
    ("reset all", [W, W, W]),
    ("reset default_transaction_read_only", [W, W, W]),
    ("discard all", [W, W, W]),
    ("begin read write", [W, W, W]),
    ("start transaction read write", [W, W, W]),
    ("pragma query_only = off", [W, W, W]),
    ("pragma query_only(0)", [W, W, W]),
    ("pragma \"query_only\" = 0", [W, W, W]),
    ("explain pragma query_only = off", [W, W, W]),
    (
        "select set_config('default_transaction_read_only', 'off', false)",
        [W, W, W],
    ),
    (
        "select pg_catalog.\"set_config\" /* x */ ('a', 'b', false)",
        [W, W, W],
    ),
    ("select U&\"set\\005Fconfig\"('a', 'b', false)", [W, W, W]),
    // Writes, and everything not recognized.
    ("delete from t", [W, W, W]),
    (
        "with d as (delete from t returning *) select * from d",
        [W, W, W],
    ),
    ("select * into copy from t", [W, W, W]),
    ("select * from t into outfile '/tmp/x'", [W, W, W]),
    ("select * from t for update", [W, W, W]),
    ("explain analyze delete from t", [W, W, W]),
    ("explain (\"analyze\") delete from t", [W, W, W]),
    ("explain analyze execute p", [W, W, W]),
    ("select 1; delete from t", [W, W, W]),
    ("select 1; select 2", [W, W, W]),
    ("call p()", [W, W, W]),
    ("do $$ begin null; end $$", [W, W, W]),
    ("copy (select 1) to program 'true'", [W, W, W]),
    ("vacuum", [W, W, W]),
    ("analyze t", [W, W, W]),
    ("lock tables t write", [W, W, W]),
    ("commit prepared 'x'", [W, W, W]),
    ("pragma wal_checkpoint", [W, W, W]),
    ("pragma optimize", [W, W, W]),
    ("pragma user_version = 2", [W, W, W]),
    ("select 'unclosed", [W, W, W]),
    ("grant select on t to u", [W, W, W]),
    ("frobnicate", [W, W, W]),
    // MySQL executable comments: which of them run depends on the server's
    // version, comment by comment, so no reading of one is trusted.
    (
        "SELECT 1 /*!999999 , ' */ /*! ; COMMIT; SET SESSION TRANSACTION READ WRITE; DROP TABLE t -- ' */",
        [R, W, R],
    ),
    ("select /*! 1 */", [R, W, R]),
    ("select 1 /*!50100 , 2 */", [R, W, R]),
    ("select 1 /*M! , 2 */", [R, W, R]),
    ("select '/*! x */'", [R, R, R]),
    ("select 1 -- /*! x */", [R, R, R]),
    // Optimizer hints; a quoted string in one can hold its `*/`.
    ("select /*+ MAX_EXECUTION_TIME(1000) */ 1", [R, R, R]),
    ("select /*+ x('*/') */ 1; drop table t -- '", [R, W, R]),
    ("select /*+ # */ 1", [R, W, R]),
    ("select /*+ /* */ 1", [W, W, R]),
    // Dollar quotes: MySQL 9 has them, and a PostgreSQL tag may hold any
    // non-ASCII character.
    ("select $x$ ' $x$; drop table t; -- '", [W, W, R]),
    ("select $×$ ' $×$; drop table t; -- '", [W, W, R]),
    ("select $1a$ ' $1a$; drop table t; -- '", [R, W, R]),
    // MariaDB's `sql_mode=MSSQL` quotes an identifier with brackets.
    ("select 1 as [']; drop table t; -- '", [R, W, W]),
    // MySQL's `--` needs ASCII white space.
    (
        "select 1 --\u{a0}from (select 1 as \u{a0}) x; drop table t",
        [R, W, R],
    ),
    // A PostgreSQL line comment ends at a carriage return too.
    ("select 1 -- x\r; drop table t", [W, R, R]),
    ("select 1 -- x\r into copy", [W, R, R]),
    // Only a character set that cannot swallow a quote or a backslash.
    ("set names gbk", [W, W, W]),
    ("set character set sjis", [W, W, W]),
    ("set client_encoding = 'SJIS'", [W, W, W]),
    ("set client_encoding to 'UTF8'", [S, W, W]),
    ("set names 'utf8'", [S, S, W]),
    // A syntax error on PostgreSQL, so its answer there does not matter.
    ("set names utf8mb4 collate utf8mb4_bin", [S, S, W]),
    ("select $$hello world$$", [R, R, R]),
    ("set names utf8mb4, global read_only = 0", [W, W, W]),
    ("set names utf8mb4, transaction_read_only = 0", [W, W, W]),
    (
        "set character set utf8mb4, @@global.read_only = 0",
        [W, W, W],
    ),
    // Functions that run SQL from a string, or act on the server.
    (
        "select query_to_xml('select 1', true, false, '')",
        [W, W, W],
    ),
    (
        "select pg_catalog.\"query_to_xml_and_xmlschema\"('x', true, false, '')",
        [W, W, W],
    ),
    ("select query_to_xmlschema('x', true, false, '')", [W, W, W]),
    ("select cursor_to_xml('c', 1, true, false, '')", [W, W, W]),
    ("select ts_stat('select 1')", [W, W, W]),
    ("select ts_rewrite('a'::tsquery, 'select 1')", [W, W, W]),
    ("select * from crosstab('select 1') x (a int)", [W, W, W]),
    (
        "select * from connectby('t', 'a', 'b', '1', 0) x (a int)",
        [W, W, W],
    ),
    ("select pg_promote()", [W, W, W]),
    ("select pg_drop_replication_slot('s')", [W, W, W]),
    ("select pg_create_physical_replication_slot('s')", [W, W, W]),
    ("select pg_replication_slot_advance('s', '0/0')", [W, W, W]),
    ("select pg_replication_origin_drop('o')", [W, W, W]),
    (
        "select * from pg_logical_slot_get_changes('s', null, null)",
        [W, W, W],
    ),
    ("select pg_logical_emit_message(false, 'a', 'b')", [W, W, W]),
    ("select pg_backup_start('l')", [W, W, W]),
    ("select pg_start_backup('l')", [W, W, W]),
    ("select pg_switch_wal()", [W, W, W]),
    ("select pg_wal_replay_pause()", [W, W, W]),
    ("select pg_create_restore_point('p')", [W, W, W]),
    ("select pg_stat_reset_shared('bgwriter')", [W, W, W]),
    ("select pg_notify('c', 'p')", [W, W, W]),
    ("select pg_advisory_lock(1)", [W, W, W]),
    ("select dblink_connect('x')", [W, W, W]),
    ("select lo_put(1, 0, 'x')", [W, W, W]),
    ("select get_lock('a', 1)", [W, W, W]),
    ("select group_replication_set_as_primary('u')", [W, W, W]),
    ("select pg_wal_lsn_diff('0/0', '0/0')", [R, R, R]),
    ("select pg_current_wal_lsn()", [R, R, R]),
    ("select lo_get(1)", [R, R, R]),
    // A reading that ends inside a string, in text with no `;` anywhere
    // code, is one the server rejects whole: it runs nothing.
    (
        "select * from t where v like '50\\%' escape '\\'",
        [R, R, R],
    ),
    ("select * from t where v = 'C:\\'", [R, R, R]),
    ("select * from t where v = 'O\\'Brien'", [R, R, W]),
    ("delete from t where v = 'C:\\'", [W, W, W]),
    ("select 'C:\\'; drop table t", [W, W, W]),
    ("drop table t; select 'C:\\'", [W, W, W]),
];

#[test]
fn each_statement_has_one_answer_per_engine() {
    let mut wrong = Vec::new();
    for (sql, expected) in TABLE {
        for kind in ENGINES {
            let got = access(sql, kind);
            if got != expected[column(kind)] {
                wrong.push(format!("{kind:?}: {sql}: {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Text a server of the engine runs that a reading could have skipped:
/// none of these may be judged a read.
#[test]
fn what_the_server_runs_is_not_skipped() {
    for sql in [
        // `E'…'` continued on the next line keeps its escapes.
        "select '\\', e'a'\n'\\'' ; drop table t; --'",
        "select '\\', E'a' -- c\r '\\'' ; drop table t; --'",
        // Bit strings never take backslash escapes.
        "select b'\\', '\\'' ; drop table t; --'",
        "select x'\\', '\\'' ; drop table t; --'",
    ] {
        assert_eq!(access(sql, Kind::Postgres), W, "{sql}");
    }
}

#[test]
fn an_executable_comment_always_asks_and_leaves_the_transaction_unknown() {
    let sql = "insert into t values (1) /*!999999 ' */ /*! ; COMMIT */";
    let open = crate::tx::State {
        tx: TxState::Open,
        ..crate::tx::State::default()
    };
    let after = crate::tx::after(open, sql, Kind::Mysql, true);
    assert!(after.unknown && after.tx == TxState::Open, "{after:?}");
    let (mut b, dir) = file_workbench("guard-exec-ask", true, DDL);
    b.conn.as_mut().expect("connected").kind = Kind::Mysql;
    b.tx = TxState::Open;
    assert!(b.asks("SELECT 1 /*! , 2 */"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mcp_refuses_every_executable_comment() {
    for sql in ["SELECT /*! 1 */", "SELECT 1 /*!999999 ' */ /*! , 2 */"] {
        assert!(
            mcp_share::check_query_for(sql, Kind::Mysql).is_err(),
            "{sql}"
        );
        assert!(mcp_share::check_query(sql).is_err(), "{sql}");
    }
}

#[test]
fn mcp_takes_an_ordinary_read_with_a_backslash() {
    for (sql, kind) in [
        (
            r"SELECT * FROM t WHERE v LIKE '50\%' ESCAPE '\'",
            Kind::Postgres,
        ),
        (r"SELECT * FROM t WHERE v = 'C:\'", Kind::Postgres),
        (r"SELECT * FROM t WHERE v = 'O\'Brien'", Kind::Mysql),
    ] {
        assert_eq!(
            mcp_share::check_query_for(sql, kind).as_deref(),
            Ok(sql),
            "{kind:?}"
        );
    }
    assert!(mcp_share::check_query_for("SELECT 'unclosed", Kind::Mysql).is_err());
}

/// MCP sends a piece cut out of the text, so that piece is judged too: a
/// reading thrown out on the whole text can be complete, and write, on it.
#[test]
fn mcp_judges_the_text_it_sends() {
    for (sql, kind) in [
        (
            "SELECT 'a\\'', dblink_exec($$dbname=d$$, $$delete from t$$) -- '; /*\n' */",
            Kind::Postgres,
        ),
        (
            "SELECT 'a\\', 1 INTO OUTFILE '/tmp/x' -- '; /*\n' */",
            Kind::Mysql,
        ),
    ] {
        let sent = mcp_share::check_query_for(sql, kind);
        assert!(sent.is_err(), "{kind:?} sends {sent:?}");
    }
}

/// Every spelling that runs the statement it explains.
#[test]
fn every_explain_that_executes_is_seen() {
    for (sql, kind) in [
        ("explain analyze delete from t", Kind::Postgres),
        ("EXPLAIN ANALYSE delete from t", Kind::Postgres),
        ("explain (analyze, verbose) delete from t", Kind::Postgres),
        ("explain (\"analyze\") delete from t", Kind::Postgres),
        (
            "/* c */ -- d\n explain analyze delete from t",
            Kind::Postgres,
        ),
        ("select 1; explain analyze delete from t", Kind::Postgres),
        ("explain analyze delete from t", Kind::Mysql),
        ("describe analyze delete from t", Kind::Mysql),
        ("desc analyze delete from t", Kind::Mysql),
        ("desc format=tree analyze delete from t", Kind::Mysql),
        ("analyze delete from t", Kind::Mysql),
        ("analyze format=json delete from t", Kind::Mysql),
        ("/*! explain analyze */ delete from t", Kind::Mysql),
        (
            "/*!999999 ' */ /*! EXPLAIN ANALYZE */ delete from t",
            Kind::Mysql,
        ),
        (
            "explain /*!999999 ' */ /*! ANALYZE */ delete from t",
            Kind::Mysql,
        ),
    ] {
        assert!(crate::tx::explain_executes(sql, kind), "{kind:?}: {sql}");
    }
    for (sql, kind) in [
        ("explain delete from t", Kind::Postgres),
        ("explain analyze delete from t", Kind::Sqlite),
        ("analyze t", Kind::Postgres),
        ("analyze table t", Kind::Mysql),
        ("analyze local table t", Kind::Mysql),
        ("analyze no_write_to_binlog table t", Kind::Mysql),
        ("describe t", Kind::Mysql),
        ("select 'explain analyze'", Kind::Mysql),
    ] {
        assert!(!crate::tx::explain_executes(sql, kind), "{kind:?}: {sql}");
    }
    assert!(!crate::ai_features::explain_only_plans(
        "/*!999999 ' */ /*! ANALYZE */ delete from t",
        Kind::Mysql
    ));
}

/// A workbench that reads its SQL as `PostgreSQL` does, on `SQLite`: what
/// is sent is what matters here, and the log holds it.
fn as_postgres(name: &str) -> (Browser, std::path::PathBuf) {
    let (mut b, dir) = file_workbench(name, true, DDL);
    b.conn.as_mut().expect("connected").kind = Kind::Postgres;
    (b, dir)
}

/// The statements sent since the log was cleared, oldest first.
fn sent(b: &Browser) -> Vec<String> {
    let mut all: Vec<String> = b.log.entries.iter().map(|e| e.sql.clone()).collect();
    all.reverse();
    all
}

fn answer_yes(b: &mut Browser) {
    assert_eq!(b.view, View::Confirm, "{:?}", b.message);
    press(b, KeyCode::Char('y'));
    while b.query_running() {
        b.poll_query();
    }
}

const EXPLAINED: &str = "EXPLAIN ANALYZE DELETE FROM t WHERE id = 1";

#[test]
fn a_typed_explain_analyze_is_rolled_back_by_execute() {
    let (mut b, dir) = as_postgres("guard-typed");
    b.log = crate::store::Log::default();
    run(&mut b, EXPLAINED);
    answer_yes(&mut b);
    assert_eq!(sent(&b), ["BEGIN", EXPLAINED, "ROLLBACK"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_typed_explain_analyze_is_rolled_back_by_execute_all_and_a_file() {
    let (mut b, dir) = as_postgres("guard-typed-all");
    b.log = crate::store::Log::default();
    b.run_script(&format!("{EXPLAINED};"));
    answer_yes(&mut b);
    assert_eq!(sent(&b), ["BEGIN", EXPLAINED, "ROLLBACK"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_typed_explain_analyze_keeps_the_users_transaction() {
    let (mut b, dir) = as_postgres("guard-typed-tx");
    for all in [false, true] {
        b.tx = TxState::Open;
        b.log = crate::store::Log::default();
        if all {
            b.run_script(EXPLAINED);
            answer_yes(&mut b);
        } else {
            run(&mut b, EXPLAINED);
            // A narrow write inside a transaction does not ask.
            if b.view == View::Confirm {
                answer_yes(&mut b);
            }
        }
        let sent = sent(&b);
        assert_eq!(
            sent.first().map(String::as_str),
            Some("SAVEPOINT vix_explain")
        );
        assert!(
            !sent.iter().any(|s| s == "ROLLBACK" || s == "BEGIN"),
            "{sent:?}"
        );
        assert_eq!(b.tx, TxState::Open);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn write_mode_does_not_change_inside_a_postgres_transaction() {
    let (mut b, dir) = as_postgres("guard-f8");
    for (tx, unknown) in [
        (TxState::Open, false),
        (TxState::Aborted, false),
        (TxState::None, true),
    ] {
        b.tx = tx;
        b.tx_doubt.unknown = unknown;
        b.log = crate::store::Log::default();
        b.toggle_write_mode();
        assert!(b.write_enabled(), "{tx:?} {unknown}");
        assert_eq!(b.message, Some(t!("msg.db_write_mode_tx").to_string()));
        assert!(sent(&b).is_empty(), "nothing is sent");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_mistyped_commit_leaves_a_postgres_transaction_unknown() {
    let open = crate::tx::State {
        tx: TxState::Open,
        ..crate::tx::State::default()
    };
    for sql in ["COMMIT WRK", "ROLLBACK TRANSACTON", "END x"] {
        let after = crate::tx::after(open, sql, Kind::Postgres, false);
        assert!(
            after.unknown && after.tx != TxState::None,
            "{sql}: {after:?}"
        );
    }
    for sql in ["COMMIT", "commit work", "COMMIT TRANSACTION AND NO CHAIN"] {
        let after = crate::tx::after(open, sql, Kind::Postgres, false);
        assert!(
            !after.unknown && after.tx == TxState::None,
            "{sql}: {after:?}"
        );
    }
}

#[test]
fn an_update_or_delete_without_where_changes_every_row() {
    for sql in [
        "delete from t",
        "DELETE FROM t -- where",
        "delete from t where_clause",
        "update t set a = 1",
        "update t set a = (select b from u where c = 1)",
        "with d as (delete from t returning *) select * from d where x = 1",
        "delete t from t join u using (id)",
        "explain analyze delete from t",
        // SQLite reads no further than a NUL.
        "delete from t\0 where id = 1",
        "do $$ begin delete from t; delete from u where 1 = 1; end $$",
        "delete from t; select * from t where id = 1",
    ] {
        assert!(changes_every_row(sql, &Lexer::ALL), "{sql}");
    }
    for sql in [
        "delete from t where id = 1",
        "update t set a = 1 where id = 1",
        "update t set a = (select 1) where id = 1",
        "with d as (select 1) delete from t where id in (select * from d)",
        "select * from t for update",
        "insert into t values (1) on conflict (id) do update set a = 2",
        "insert into t values (1) on duplicate key update a = 2",
        "create table u (t_id int references t on delete cascade on update set null)",
        "grant update, delete on t to u",
        "merge into t using u on t.id = u.id when matched then update set a = 1",
        "select 'delete from t'",
    ] {
        assert!(!changes_every_row(sql, &Lexer::ALL), "{sql}");
    }
}

/// Under its own engine's rules `#>>` is an operator, not a comment that
/// hides the `WHERE`.
#[test]
fn a_where_is_read_with_the_engines_own_rules() {
    let sql = "update t set a = j #>> '{x}' where id = 1";
    assert!(!changes_every_row(sql, Lexer::all_for(Kind::Postgres)));
    assert!(changes_every_row(sql, Lexer::all_for(Kind::Mysql)));
}

#[test]
fn the_confirmation_says_why_it_asks() {
    let (mut b, dir) = file_workbench("guard-why", true, DDL);
    assert_eq!(b.pending_reasons().len(), 0);
    run(&mut b, "DROP TABLE t");
    assert_eq!(
        b.pending_reasons(),
        [
            t!("ui.db_confirm_why_destructive").to_string(),
            t!("ui.db_confirm_why_no_transaction").to_string(),
        ]
    );
    press(&mut b, KeyCode::Char('n'));
    b.begin_tx();
    run(&mut b, "DELETE FROM t");
    assert_eq!(
        b.pending_reasons(),
        [t!("ui.db_confirm_why_every_row").to_string()]
    );
    press(&mut b, KeyCode::Char('n'));
    run(&mut b, "INSERT INTO t VALUES (3, 'c')");
    assert_eq!(
        b.view,
        View::Workbench,
        "a narrow write inside a transaction"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_confirmation_scrolls_and_starts_at_the_top() {
    let (mut b, dir) = file_workbench("guard-scroll", true, DDL);
    b.view_scroll = 7;
    run(&mut b, "DROP TABLE t");
    assert_eq!(b.view_scroll, 0);
    press(&mut b, KeyCode::PageDown);
    press(&mut b, KeyCode::Up);
    press(&mut b, KeyCode::Down);
    assert_eq!(b.view_scroll, 10);
    press(&mut b, KeyCode::PageUp);
    press(&mut b, KeyCode::Down);
    press(&mut b, KeyCode::Home);
    assert_eq!(b.view_scroll, 0);
    assert_eq!(b.view, View::Confirm);
    // A chord is not the `y` that runs.
    b.handle_key(
        vix_input::KeyEvent::new(KeyCode::Char('y'), vix_input::KeyModifiers::CONTROL),
        crate::Pages::default(),
    );
    assert_eq!(b.view, View::Confirm);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn row_search_refuses_a_condition_that_could_act() {
    let (b, dir) = file_workbench("guard-search", true, DDL);
    assert!(b.writes("SELECT * FROM t WHERE id = set_config('a', 'b', false)"));
    assert!(b.writes("SELECT * FROM t WHERE 1; DELETE FROM t"));
    assert!(!b.writes("SELECT * FROM t WHERE replace(v, 'a', 'b') = 'b'"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pragma_cannot_switch_the_server_guard_off_while_read_only() {
    let (mut b, dir) = file_workbench("guard-pragma", false, DDL);
    run(&mut b, "PRAGMA query_only = OFF");
    assert_eq!(cell(&mut b, "PRAGMA query_only"), "1");
    assert_eq!(b.message, Some(t!("msg.db_read_only").to_string()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unrecognized_statement_asks_before_it_runs() {
    let (mut b, dir) = file_workbench("guard-unknown", true, DDL);
    run(&mut b, "PRAGMA user_version = 7");
    assert_eq!(b.view, View::Confirm);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mysql_has_a_server_side_read_only_switch() {
    assert_eq!(
        read_only_sql(Kind::Mysql, true).as_deref(),
        Some("SET SESSION TRANSACTION READ ONLY")
    );
    assert_eq!(
        read_only_sql(Kind::Mysql, false).as_deref(),
        Some("SET SESSION TRANSACTION READ WRITE")
    );
}

#[test]
fn mcp_refuses_what_would_change_the_session_guard() {
    for (sql, kind) in [
        ("EXPLAIN PRAGMA query_only = OFF", Kind::Sqlite),
        (
            "SELECT set_config('default_transaction_read_only', 'off', false)",
            Kind::Postgres,
        ),
    ] {
        assert!(mcp_share::check_query_for(sql, kind).is_err(), "{sql}");
    }
}

#[test]
fn enter_cancels_the_confirmation_and_only_y_runs() {
    let (mut b, dir) = file_workbench("guard-enter", true, DDL);
    run(&mut b, "DELETE FROM t WHERE id = 1");
    assert_eq!(b.view, View::Confirm);
    press(&mut b, KeyCode::Enter);
    while b.query_running() {
        b.poll_query();
    }
    assert_eq!(b.view, View::Workbench);
    assert_eq!(cell(&mut b, "SELECT count(*) FROM t"), "2");
    let _ = std::fs::remove_dir_all(dir);
}

/// The host replays a paste as keystrokes unless the workbench takes it:
/// pasted text must never be the `y` that runs.
#[test]
fn a_paste_cannot_answer_the_confirmation() {
    let (mut b, dir) = file_workbench("guard-paste", true, DDL);
    run(&mut b, "DELETE FROM t WHERE id = 1");
    assert_eq!(b.view, View::Confirm);
    assert!(b.paste("yes\n"), "the paste is taken and dropped");
    assert_eq!(b.view, View::Confirm);
    assert_eq!(cell(&mut b, "SELECT count(*) FROM t"), "2");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_without_where_asks_even_inside_a_transaction() {
    for sql in [
        "DELETE FROM t",
        "UPDATE t SET v = 'x'",
        "ALTER TABLE t DROP COLUMN v",
    ] {
        assert!(
            editor::needs_confirmation(sql, Environment::Local, true),
            "{sql}"
        );
    }
}

#[test]
fn reconnecting_keeps_the_server_guard_in_step_with_write_mode() {
    for writable in [false, true] {
        let (mut b, dir) = file_workbench("guard-reconnect", writable, DDL);
        b.toggle_write_mode();
        b.query = editor::Query::from_text(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c",
        );
        b.execute();
        assert!(b.query_running(), "{:?}", b.message);
        b.cancel_query();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while b.reconnect_running() {
            b.poll_reconnect();
            assert!(std::time::Instant::now() < deadline, "reconnect stalled");
            std::thread::yield_now();
        }
        let want = if b.write_enabled() { "0" } else { "1" };
        assert_eq!(
            cell(&mut b, "PRAGMA query_only"),
            want,
            "writable={writable}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
