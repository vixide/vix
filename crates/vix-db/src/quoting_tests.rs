//! No value can end its literal, per engine and per server setting (T1161),
//! and text stays text (T1162).
//!
//! [`read_literal`] reads a literal the way a server does, independently of
//! the code that writes it; the property tests feed it what every SQL builder
//! of the workbench produces. The rest drive the workbench on real `SQLite`
//! files.

use proptest::prelude::*;
use vix_input::KeyCode;

use crate::connect::Kind;
use crate::test_support::{ctrl, file_workbench, press, preview, select_table, typed};
use crate::{
    Browser, Pane, View, catalog, compare, import, params, row_filter, staging, table_export,
};

/// Every server setting that changes how a string literal is read: the engine
/// and whether a backslash escapes inside a plain `'…'`
/// (`standard_conforming_strings = off`, or `MySQL` without
/// `NO_BACKSLASH_ESCAPES`).
const READINGS: [(Kind, bool); 5] = [
    (Kind::Sqlite, false),
    (Kind::Postgres, false),
    (Kind::Postgres, true),
    (Kind::Mysql, false),
    (Kind::Mysql, true),
];

/// The bytes of `X'…'` hex digits at the start of `s`, and what follows.
fn read_hex(s: &str) -> Option<(String, &str)> {
    let (digits, rest) = s.split_once('\'')?;
    let bytes: Option<Vec<u8>> = digits
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    Some((String::from_utf8(bytes?).ok()?, rest))
}

/// The body of a quoted string whose opening quote is already consumed.
fn read_quoted(s: &str, backslash: bool) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' && backslash {
            let (_, next) = chars.next()?;
            if next == '0' && chars.as_str().starts_with("00") {
                chars.next();
                chars.next();
                out.push('\0');
            } else {
                out.push(next);
            }
        } else if c == '\'' {
            let rest = s.get(i + 1..)?;
            if rest.starts_with('\'') {
                chars.next();
                out.push('\'');
            } else {
                return Some((out, rest));
            }
        } else {
            out.push(c);
        }
    }
    None
}

/// Read one literal at the start of `sql` as `reading` does: its value and the
/// text after it. `None` when no literal is closed there.
fn read_literal((kind, backslash): (Kind, bool), sql: &str) -> Option<(String, &str)> {
    match kind {
        Kind::Postgres if sql.starts_with("E'") => read_quoted(sql.get(2..)?, true),
        Kind::Mysql if sql.starts_with("_utf8mb4 X'") => read_hex(sql.get(11..)?),
        Kind::Sqlite if sql.starts_with("CAST(X'") => {
            let (value, rest) = read_hex(sql.get(7..)?)?;
            Some((value, rest.strip_prefix(" AS TEXT)")?))
        }
        _ if sql.starts_with('\'') => read_quoted(sql.get(1..)?, backslash),
        Kind::Sqlite => {
            let end = sql
                .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
                .unwrap_or(sql.len());
            (end > 0).then(|| (sql[..end].to_string(), &sql[end..]))
        }
        _ => None,
    }
}

/// The literal at the start of `sql` is exactly `value`, followed by `after`,
/// under every reading of `kind`.
fn assert_literal(kind: Kind, sql: &str, value: &str, after: &str) {
    for reading in READINGS.into_iter().filter(|(k, _)| *k == kind) {
        let read = read_literal(reading, sql);
        assert_eq!(read, Some((value.to_string(), after)), "{reading:?}: {sql}");
    }
}

/// Values that try to end a literal, numbers that look like other numbers, and
/// anything at all.
fn values() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9'\"`\\\\;:_%!=. \\-\n\u{0}é]{0,16}",
        "[-+]?[0-9]{0,20}(\\.[0-9]{0,6})?",
        any::<String>(),
    ]
}

proptest! {
    #[test]
    fn quote_value_never_lets_a_value_end_its_literal(value in values()) {
        for kind in [Kind::Sqlite, Kind::Postgres, Kind::Mysql] {
            let sql = format!("{} END", catalog::quote_value(kind, &value));
            assert_literal(kind, &sql, &value, " END");
        }
    }

    #[test]
    fn staged_values_and_row_searches_never_end_their_literal(value in values()) {
        for kind in [Kind::Sqlite, Kind::Postgres, Kind::Mysql] {
            if !value.starts_with('=') && !value.starts_with("\\=") {
                let sql = format!("{} END", staging::value_sql(kind, &value));
                assert_literal(kind, &sql, &value, " END");
            }
            let value = value.trim();
            if !value.is_empty() {
                let clause = row_filter::where_clause(kind, "c", row_filter::Op::Equals, value)
                    .expect("a clause");
                let lit = clause.split_once(" = ").expect("an =").1;
                assert_literal(kind, &format!("{lit} END"), value, " END");
            }
        }
    }

    #[test]
    fn imported_values_never_end_their_literal(first in values(), second in values()) {
        for kind in [Kind::Sqlite, Kind::Postgres, Kind::Mysql] {
            let records = vec![
                vec!["a".to_string(), "b".to_string()],
                vec![first.clone(), second.clone()],
            ];
            let sql = import::statements(kind, "t", &records).remove(1);
            let rest = sql.split_once(" VALUES (").expect("values").1;
            for reading in READINGS.into_iter().filter(|(k, _)| *k == kind) {
                let (a, rest) = read_literal(reading, rest).expect("first literal");
                let rest = rest.strip_prefix(", ").expect("a comma");
                let (b, rest) = read_literal(reading, rest).expect("second literal");
                assert_eq!((a, b, rest), (first.clone(), second.clone(), ")"), "{sql}");
            }
        }
    }

    #[test]
    fn dumped_values_never_end_their_literal(value in values()) {
        for kind in [Kind::Sqlite, Kind::Postgres, Kind::Mysql] {
            let text = table_export::Value::Text(value.clone());
            let sql = format!("{} END", table_export::sql_literal(kind, &text));
            // A dump keeps text as text: never a bare number.
            prop_assert!(!sql.starts_with(|c: char| c.is_ascii_digit() || c == '-'), "{sql}");
            assert_literal(kind, &sql, &value, " END");
        }
    }

    #[test]
    fn parameters_never_end_their_literal(value in values()) {
        for kind in [Kind::Sqlite, Kind::Postgres, Kind::Mysql] {
            let values = [("v".to_string(), value.clone())];
            let sql = params::substitute_for(kind, "SELECT :v END", &values);
            let rest = sql.strip_prefix("SELECT ").expect("the prefix");
            assert_literal(kind, rest, &value, " END");
        }
    }
}

#[test]
fn catalog_queries_quote_names_for_their_engine() {
    let name = r"a\' OR 1=1 -- ";
    let sql = catalog::primary_key_sql(Kind::Mysql, "app", name);
    let rest = sql.split_once("table_name = ").expect("the table").1;
    for reading in READINGS.into_iter().filter(|(k, _)| *k == Kind::Mysql) {
        assert_eq!(
            read_literal(reading, rest).expect("closed").0,
            name,
            "{sql}"
        );
    }
    let schema = compare::read::postgres_sql(name).remove(0);
    let rest = schema.split_once("nspname = ").expect("the schema").1;
    assert_literal(Kind::Postgres, rest, name, "");
    let q = crate::relations::relations_sql(Kind::Mysql, "app", name).outgoing;
    let rest = q.split_once("table_name = ").expect("the table").1;
    for reading in READINGS.into_iter().filter(|(k, _)| *k == Kind::Mysql) {
        assert_eq!(read_literal(reading, rest).expect("closed").0, name, "{q}");
    }
}

/// Rows of `sql` on the workbench's session.
fn query(b: &mut Browser, sql: &str) -> Vec<Vec<String>> {
    b.session
        .as_mut()
        .expect("a session")
        .run(sql)
        .expect("query")
        .1
}

/// Codes that look alike as numbers and differ as text, and a child of one.
const CODES: &[&str] = &[
    "CREATE TABLE parent (code TEXT PRIMARY KEY, name TEXT)",
    "CREATE TABLE child (id INTEGER PRIMARY KEY, code TEXT REFERENCES parent(code))",
    "INSERT INTO parent VALUES ('007', 'bond'), ('7', 'seven')",
    "INSERT INTO child VALUES (1, '007')",
];

/// Set the cell at `row`/`col` of the preview to `new` (replacing what it
/// holds) and stage it.
fn edit_cell(b: &mut Browser, row: usize, col: usize, new: &str) {
    b.grid.sel = row;
    b.grid.cur_col = col;
    press(b, KeyCode::Char('i'));
    assert_eq!(b.view, View::CellEdit, "{:?}", b.message);
    b.edit_input.clear();
    typed(b, new);
    press(b, KeyCode::Enter);
}

#[test]
fn following_a_text_key_finds_that_key() {
    let (mut b, dir) = file_workbench("t1162-follow", false, CODES);
    preview(&mut b, "child");
    b.grid.cur_col = 1;
    press(&mut b, KeyCode::Char('f'));
    assert_eq!(b.grid.rows, [["007", "bond"]], "{:?}", b.grid_source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_parameter_value_stays_the_text_it_was() {
    let (mut b, dir) = file_workbench("t1162-param", false, CODES);
    b.query = crate::editor::Query::from_text("SELECT name FROM parent WHERE code = :code");
    b.focus = Pane::Editor;
    b.execute();
    assert_eq!(b.view, View::Params);
    typed(&mut b, "007");
    press(&mut b, KeyCode::Enter);
    while b.query_running() {
        b.poll_query();
    }
    assert_eq!(b.grid.rows, [["bond"]], "{:?}", b.message);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn committing_an_edit_changes_the_row_with_that_text_key() {
    let (mut b, dir) = file_workbench("t1162-commit", true, CODES);
    preview(&mut b, "parent");
    let row = b.grid.rows.iter().position(|r| r[0] == "007").expect("007");
    edit_cell(&mut b, row, 1, "00123");
    press(&mut b, KeyCode::Char('W'));
    assert_eq!(
        query(&mut b, "SELECT code, name FROM parent ORDER BY code"),
        [["007", "00123"], ["7", "seven"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn integer_keys_and_columns_still_match() {
    let (mut b, dir) = file_workbench(
        "t1162-int",
        true,
        &[
            "CREATE TABLE t (id INTEGER PRIMARY KEY, n INTEGER)",
            "INSERT INTO t VALUES (7, 1), (8, 1)",
        ],
    );
    preview(&mut b, "t");
    edit_cell(&mut b, 0, 1, "00123");
    press(&mut b, KeyCode::Char('W'));
    assert_eq!(
        query(&mut b, "SELECT id, n, typeof(n) FROM t ORDER BY id"),
        [["7", "123", "integer"], ["8", "1", "integer"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_column_without_a_type_keeps_the_type_it_was_read_with() {
    let (mut b, dir) = file_workbench(
        "t1162-typeless",
        true,
        &[
            "CREATE TABLE t (k PRIMARY KEY, n, note TEXT)",
            "INSERT INTO t VALUES (7, 1, 'int'), ('9', '1', 'text')",
        ],
    );
    preview(&mut b, "t");
    // An integer key and value, then a text key and value.
    let int = b.grid.rows.iter().position(|r| r[2] == "int").expect("int");
    let text = b
        .grid
        .rows
        .iter()
        .position(|r| r[2] == "text")
        .expect("text");
    edit_cell(&mut b, int, 1, "2");
    edit_cell(&mut b, text, 1, "3");
    press(&mut b, KeyCode::Char('W'));
    assert_eq!(
        query(&mut b, "SELECT n, typeof(n), note FROM t ORDER BY note"),
        [["2", "integer", "int"], ["3", "text", "text"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_typeless_text_key_never_writes_the_number_beside_it() {
    let (mut b, dir) = file_workbench(
        "t1162-twin",
        true,
        &[
            "CREATE TABLE t (k PRIMARY KEY, note TEXT)",
            "INSERT INTO t VALUES (7, 'same'), ('7', 'same')",
        ],
    );
    preview(&mut b, "t");
    // The preview lists the integer key first; edit the text one.
    edit_cell(&mut b, 1, 1, "changed");
    press(&mut b, KeyCode::Char('W'));
    // The two keys look alike, so the commit may be refused, but the integer
    // row is never written.
    assert_eq!(
        query(&mut b, "SELECT note FROM t WHERE typeof(k) = 'integer'"),
        [["same"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_loaded_value_that_starts_with_equals_is_not_run_when_edited() {
    let (mut b, dir) = file_workbench(
        "t1162-equals",
        true,
        &[
            "CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT, b TEXT, c TEXT)",
            r"INSERT INTO t VALUES (1, '=1+1', '\=x', 'plain')",
        ],
    );
    preview(&mut b, "t");
    edit_cell(&mut b, 0, 1, "=1+10");
    edit_cell(&mut b, 0, 2, r"\=xy");
    // Typed on a value that did not start with it, `=` is still an expression.
    edit_cell(&mut b, 0, 3, "=upper('q')");
    press(&mut b, KeyCode::Char('W'));
    assert_eq!(
        query(&mut b, "SELECT a, b, c FROM t"),
        [["=1+10", r"\=xy", "Q"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_row_search_for_a_text_value_finds_only_that_text() {
    let (mut b, dir) = file_workbench("t1162-search", false, CODES);
    preview(&mut b, "parent");
    press(&mut b, KeyCode::Char('F'));
    press(&mut b, KeyCode::Up); // from the value to the operator
    press(&mut b, KeyCode::Right); // from "contains" to "="
    typed(&mut b, "007");
    press(&mut b, KeyCode::Enter);
    assert_eq!(
        b.grid.rows,
        [["007", "bond"]],
        "{:?} {:?}",
        b.message,
        b.server_filter
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_imported_text_value_keeps_its_zeros() {
    let (mut b, dir) = file_workbench("t1162-import", true, CODES);
    let csv = dir.join("codes.csv");
    std::fs::write(&csv, "code\n00123\n").unwrap();
    ctrl(&mut b, 'u');
    b.import_path = csv.display().to_string();
    press(&mut b, KeyCode::Enter);
    assert_eq!(
        query(&mut b, "SELECT code FROM codes"),
        [["00123"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_exported_insert_script_keeps_text_and_quotes_names() {
    let (mut b, dir) = file_workbench("t1162-export", false, CODES);
    preview(&mut b, "parent");
    press(&mut b, KeyCode::Char('e'));
    let sql = crate::export::FORMATS
        .iter()
        .position(|f| *f == crate::export::Format::Sql)
        .expect("sql");
    b.export_format = sql;
    let out = dir.join("out.sql");
    b.export_path = out.display().to_string();
    press(&mut b, KeyCode::Enter);
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    assert!(
        text.contains(r#"INSERT INTO "parent" ("code", "name") VALUES ('007', 'bond');"#),
        "{text} {:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hostile_table_name_never_becomes_sql() {
    let (mut b, dir) = file_workbench(
        "t1161-name",
        true,
        &[
            "CREATE TABLE keep (a)",
            "CREATE TABLE x (a)",
            r#"CREATE TABLE "x""); DROP TABLE keep; --" (a)"#,
        ],
    );
    select_table(&mut b, r#"x"); DROP TABLE keep; --"#);
    b.focus = Pane::Tree;
    press(&mut b, KeyCode::Char('s'));
    assert_eq!(
        query(
            &mut b,
            "SELECT count(*) FROM sqlite_master WHERE name = 'keep'"
        ),
        [["1"]],
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dumped_table_name_never_leaves_its_comment() {
    let (mut b, dir) = file_workbench(
        "t1161-dump",
        false,
        &["CREATE TABLE \"a\nDROP TABLE keep; --\" (a)"],
    );
    select_table(&mut b, "a\nDROP TABLE keep; --");
    b.focus = Pane::Tree;
    press(&mut b, KeyCode::Char('e'));
    press(&mut b, KeyCode::Left);
    let out = dir.join("dump.sql");
    b.table_export.as_mut().expect("the dialog").path = out.display().to_string();
    press(&mut b, KeyCode::Enter);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while b.table_export_running() {
        b.poll_table_export();
        assert!(std::time::Instant::now() < deadline, "export stalled");
        std::thread::yield_now();
    }
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("{e}: {:?}", b.message));
    assert!(
        !text.lines().any(|l| l.starts_with("DROP TABLE keep")),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
