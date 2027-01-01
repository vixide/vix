//! Tests of the parent module, kept in a file of their own (T995).

use super::*;

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_string()).collect()
}

#[test]
fn postgres_sql_casts_to_text_and_filters_the_schema() {
    let sql = postgres_sql("it's");
    assert_eq!(sql.len(), 11);
    for q in &sql {
        assert!(q.starts_with("SELECT "), "{q}");
        // The schema name is always a quoted, escaped literal.
        assert!(q.contains("'it''s'"), "{q}");
    }
    // Catalog values the Any driver cannot decode are cast to text.
    for needle in [
        "pg_get_viewdef(c.oid)::text",
        "pg_get_constraintdef(con.oid)::text",
        "pg_get_indexdef(i.oid)::text",
        "pg_get_functiondef(p.oid)::text",
        "pg_get_triggerdef(t.oid)::text",
        "format_type(a.atttypid, a.atttypmod)::text",
    ] {
        assert!(sql.iter().any(|q| q.contains(needle)), "{needle}");
    }
    // Extension-owned objects are left out.
    assert!(sql.iter().filter(|q| q.contains("deptype = 'e'")).count() >= 4);
}

#[test]
fn postgres_rows_build_a_snapshot() {
    let results = vec![
        vec![row(&["1"])],
        vec![row(&["users", "people"]), row(&["orders", ""])],
        vec![
            row(&["users", "id", "integer", "NO", "", "NO", "always", ""]),
            row(&[
                "users", "email", "text", "YES", "''::text", "NO", "", "login",
            ]),
            row(&["orders", "user_id", "integer", "NO", "", "NO", "", ""]),
        ],
        vec![
            row(&["users", "users_pkey", "p", "PRIMARY KEY (id)", ""]),
            row(&["users", "users_email_key", "u", "UNIQUE (email)", ""]),
            row(&[
                "orders",
                "orders_user_fk",
                "f",
                "FOREIGN KEY (user_id) REFERENCES users(id)",
                "users",
            ]),
            row(&["orders", "positive", "c", "CHECK ((user_id > 0))", ""]),
        ],
        vec![row(&[
            "orders",
            "orders_user_idx",
            "CREATE INDEX orders_user_idx ON public.orders USING btree (user_id)",
            "NO",
        ])],
        vec![row(&["v", "NO", " SELECT id FROM users;", ""])],
        vec![row(&["v", "users", "id"])],
        vec![row(&[
            "f",
            "a integer",
            "NO",
            "CREATE OR REPLACE FUNCTION …",
        ])],
        vec![row(&["users", "t", "CREATE TRIGGER t …"])],
        vec![row(&["mood", "sad"]), row(&["mood", "happy"])],
        vec![row(&["s", "bigint", "1", "1", "1", "9", "1", "NO"])],
    ];
    let s = postgres_from_rows("public", &results);
    assert!(!s.missing);
    let users = s.table("users").unwrap();
    assert_eq!(users.comment, "people");
    assert_eq!(users.columns.len(), 2);
    assert_eq!(users.columns[0].identity, "always");
    assert!(!users.columns[0].nullable);
    assert!(users.columns[1].nullable);
    assert_eq!(users.columns[1].comment, "login");
    assert_eq!(users.primary_key.as_ref().unwrap().name, "users_pkey");
    assert_eq!(users.uniques.len(), 1);
    let orders = s.table("orders").unwrap();
    assert_eq!(orders.foreign_keys[0].references, "users");
    assert_eq!(orders.checks.len(), 1);
    assert_eq!(orders.indexes[0].name, "orders_user_idx");
    assert_eq!(s.views[0].depends_on, vec![("users".into(), "id".into())]);
    assert_eq!(s.routines[0].signature(), "f(a integer)");
    assert_eq!(s.enums[0].values, vec!["sad", "happy"]);
    assert_eq!(s.sequences[0].max, "9");
    let missing = postgres_from_rows("x", &[vec![row(&["0"])]]);
    assert!(missing.missing);
}

#[test]
fn sqlite_rows_build_a_snapshot_with_inline_constraints() {
    let results = vec![
        vec![
            row(&[
                "users",
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            ]),
            row(&[
                "orders",
                "CREATE TABLE orders (id INTEGER, user_id INTEGER)",
            ]),
        ],
        vec![
            row(&["orders", "id", "INTEGER", "0", "", "0", "0"]),
            row(&["orders", "user_id", "INTEGER", "1", "", "0", "0"]),
            row(&["users", "id", "INTEGER", "0", "", "0", "1"]),
            row(&["users", "name", "TEXT", "0", "'x'", "0", "0"]),
        ],
        vec![row(&[
            "orders",
            "0",
            "users",
            "user_id",
            "id",
            "NO ACTION",
            "CASCADE",
        ])],
        vec![row(&[
            "orders",
            "o_idx",
            "CREATE UNIQUE INDEX o_idx ON orders(user_id)",
        ])],
        vec![row(&["v", "CREATE VIEW v AS SELECT name FROM users"])],
        vec![row(&["users", "trg", "CREATE TRIGGER trg …"])],
    ];
    let s = sqlite_from_rows(&results);
    let users = s.table("users").unwrap();
    assert_eq!(
        users.primary_key.as_ref().unwrap().definition,
        "PRIMARY KEY (\"id\")"
    );
    assert_eq!(users.columns[1].default, "'x'");
    let orders = s.table("orders").unwrap();
    assert!(!orders.columns[1].nullable);
    assert_eq!(
        orders.foreign_keys[0].definition,
        "FOREIGN KEY (\"user_id\") REFERENCES \"users\" (\"id\") ON DELETE CASCADE"
    );
    assert!(orders.indexes[0].unique);
    assert_eq!(s.views[0].depends_on, vec![("users".into(), "name".into())]);
    assert_eq!(s.triggers[0].name, "trg");
    assert!(sqlite_sql().iter().all(|q| q.starts_with("SELECT ")));
}

#[test]
fn mysql_is_unsupported() {
    let err = read(Kind::Mysql, "x", &mut |_| Ok(Vec::new())).unwrap_err();
    assert!(matches!(err, ReadError::Unsupported(Kind::Mysql)));
    assert!(!supported(Kind::Mysql));
}

#[test]
fn read_runs_every_query_and_sorts() {
    let mut n = 0;
    let s = read(Kind::Sqlite, "main", &mut |_| {
        n += 1;
        Ok(Vec::new())
    })
    .unwrap();
    assert_eq!(n, sqlite_sql().len());
    assert_eq!(s.tables.len(), 0);
}

#[test]
fn a_real_sqlite_file_reads_end_to_end() {
    let mut session = Session::connect("sqlite::memory:", &[]).unwrap();
    session
        .run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL UNIQUE); \
                 CREATE TABLE orders (id INTEGER PRIMARY KEY, \
                 user_id INTEGER REFERENCES users(id), total REAL DEFAULT 0); \
                 CREATE INDEX orders_user ON orders(user_id); \
                 CREATE VIEW big AS SELECT id, total FROM orders WHERE total > 10;",
        )
        .unwrap();
    let s = read_session(&mut session, Kind::Sqlite, "main").unwrap();
    assert_eq!(s.tables.len(), 2);
    let orders = s.table("orders").unwrap();
    assert_eq!(orders.columns[2].default, "0");
    assert_eq!(orders.foreign_keys.len(), 1);
    assert_eq!(orders.indexes[0].name, "orders_user");
    assert!(
        s.views[0]
            .depends_on
            .contains(&("orders".into(), "total".into()))
    );
}

#[test]
fn read_errors_explain_and_chain() {
    let unsupported = ReadError::Unsupported(Kind::Mysql);
    assert_eq!(
        unsupported.to_string(),
        t!("msg.db_compare_unsupported", kind = Kind::Mysql.label())
    );
    assert!(std::error::Error::source(&unsupported).is_none());
    let query = ReadError::from(SessionError::NotConnected);
    assert_eq!(query.to_string(), t!("msg.db_not_connected"));
    assert!(std::error::Error::source(&query).is_some());
}

#[test]
fn engines_and_default_schemas() {
    assert!(supported(Kind::Postgres) && supported(Kind::Sqlite));
    assert!(!supported(Kind::Mysql));
    assert_eq!(default_schema(Kind::Sqlite), "main");
    assert_eq!(default_schema(Kind::Postgres), "public");
    assert_eq!(default_schema(Kind::Mysql), "public");
    assert_eq!(lit("it's"), "'it''s'");
}

#[test]
fn reading_runs_every_catalog_query_in_order() {
    let mut seen = Vec::new();
    let snapshot = read(Kind::Postgres, "app", &mut |sql| {
        seen.push(sql.to_string());
        Ok(if seen.len() == 1 {
            vec![row(&["1"])]
        } else {
            Vec::new()
        })
    })
    .unwrap();
    assert_eq!(seen, postgres_sql("app"));
    assert!(!snapshot.missing);
    assert_eq!(snapshot.schema, "app");
    let mut seen = 0;
    let sqlite = read(Kind::Sqlite, "main", &mut |_| {
        seen += 1;
        Ok(Vec::new())
    })
    .unwrap();
    assert_eq!(seen, sqlite_sql().len());
    assert_eq!(sqlite.kind, Kind::Sqlite);
}

#[test]
fn a_failing_catalog_query_stops_the_read_and_mysql_has_no_reader() {
    for kind in [Kind::Postgres, Kind::Sqlite] {
        let mut calls = 0;
        let err = read(kind, "main", &mut |_| {
            calls += 1;
            Err(SessionError::NotConnected)
        })
        .unwrap_err();
        assert!(matches!(err, ReadError::Query(_)));
        assert_eq!(calls, 1, "the first failure stops the read");
    }
    let err = read(Kind::Mysql, "x", &mut |_| Ok(Vec::new())).unwrap_err();
    assert!(matches!(err, ReadError::Unsupported(Kind::Mysql)));
    let mut s = Session::connect("sqlite::memory:", &[]).unwrap();
    assert!(matches!(
        read_session(&mut s, Kind::Mysql, "x"),
        Err(ReadError::Unsupported(_))
    ));
}

#[test]
fn sqlite_compares_only_its_main_schema() {
    // Any other name used to read `main` and label it `main`.
    let calls = std::cell::Cell::new(0usize);
    let mut run = |_: &str| {
        calls.set(calls.get() + 1);
        Ok(Vec::new())
    };
    let err = read(Kind::Sqlite, "public", &mut run).unwrap_err();
    assert!(matches!(&err, ReadError::SqliteMainOnly(n) if n == "public"));
    assert_eq!(calls.get(), 0, "no catalog query runs for another name");
    assert_eq!(
        err.to_string(),
        t!("msg.db_compare_sqlite_main_only", schema = "public").to_string()
    );
    assert!(std::error::Error::source(&err).is_none());
    // `main` itself, in any case, is read.
    for name in ["main", "MAIN", "Main"] {
        let snapshot = read(Kind::Sqlite, name, &mut run).unwrap();
        assert_eq!(snapshot.schema, "main");
    }
    assert!(calls.get() > 0);
    // A live session says the same through `read_session`.
    let mut s = Session::connect("sqlite::memory:", &[]).unwrap();
    assert!(matches!(
        read_session(&mut s, Kind::Sqlite, "aux"),
        Err(ReadError::SqliteMainOnly(_))
    ));
    // PostgreSQL still reads any schema (and says when it is missing).
    assert!(read(Kind::Postgres, "other", &mut |_| Ok(Vec::new())).is_ok());
}

#[test]
fn sqlite_hidden_columns_composite_keys_and_view_dependencies() {
    let mut live = Session::connect("sqlite::memory:", &[]).unwrap();
    for sql in [
        "CREATE TABLE p (a INTEGER, b INTEGER, c TEXT, PRIMARY KEY (a, b))",
        "CREATE TABLE c (x INTEGER, y INTEGER, g INTEGER GENERATED ALWAYS AS (x + 1) VIRTUAL, \
             FOREIGN KEY (x, y) REFERENCES p (a, b) ON DELETE CASCADE ON UPDATE NO ACTION)",
        "CREATE UNIQUE INDEX c_x ON c (x)",
        "CREATE VIEW v AS SELECT x, c FROM c JOIN p",
        "CREATE VIEW w AS SELECT * FROM v",
        "CREATE TRIGGER t AFTER INSERT ON c BEGIN SELECT 1; END",
    ] {
        live.run(sql).unwrap();
    }
    let snap = read_session(&mut live, Kind::Sqlite, "main").unwrap();
    let parent = snap.table("p").unwrap();
    let pk = parent.primary_key.as_ref().unwrap();
    assert_eq!(pk.definition, "PRIMARY KEY (\"a\", \"b\")");
    let child = snap.table("c").unwrap();
    assert!(
        child
            .columns
            .iter()
            .any(|col| col.name == "g" && col.generated)
    );
    assert_eq!(child.foreign_keys.len(), 1);
    let fk = &child.foreign_keys[0];
    assert_eq!(fk.references, "p");
    assert!(
        fk.definition
            .contains("(\"x\", \"y\") REFERENCES \"p\" (\"a\", \"b\")"),
        "{}",
        fk.definition
    );
    assert!(fk.definition.contains("ON DELETE CASCADE"));
    assert!(!fk.definition.contains("NO ACTION"));
    assert!(child.indexes.iter().any(|i| i.name == "c_x" && i.unique));
    let view_v = snap.view("v").unwrap();
    assert!(
        view_v
            .depends_on
            .contains(&("c".to_string(), "x".to_string()))
    );
    assert!(
        view_v
            .depends_on
            .contains(&("p".to_string(), "c".to_string()))
    );
    let view_w = snap.view("w").unwrap();
    assert!(
        view_w
            .depends_on
            .contains(&("v".to_string(), String::new()))
    );
    assert_eq!(snap.triggers.len(), 1);
}

#[test]
fn orphan_rows_unknown_constraint_kinds_hidden_cols_and_implicit_fk_target() {
    let mut pg_idx = 0usize;
    let pg_parts: Vec<Rows> = vec![
        vec![vec!["1".into()]],                               // 0: schema exists
        vec![vec!["t".into(), String::new()]],                // 1: tables
        vec![vec!["ghost".into(), "c".into(), "int".into()]], // 2: orphan column
        vec![
            vec!["ghost".into(), "k".into(), "p".into(), "PK".into()], // 3: orphan constraint
            vec!["t".into(), "weird".into(), "t".into(), "TRIG".into()], // unknown contype
        ],
        vec![vec!["ghost".into(), "idx".into(), "CREATE INDEX".into()]], // 4: orphan index
        vec![],                                                          // 5: views
        vec![vec!["ghost_v".into(), "t".into(), "c".into()]],            // 6: orphan view dep
        vec![],                                                          // 7: routines
        vec![],                                                          // 8: triggers
        vec![],                                                          // 9: enums
        vec![],                                                          // 10: sequences
    ];
    let pg_snap = read(Kind::Postgres, "public", &mut |_| {
        let out = pg_parts.get(pg_idx).cloned().unwrap_or_default();
        pg_idx += 1;
        Ok(out)
    })
    .unwrap();
    assert_eq!(pg_snap.tables.len(), 1);
    assert_eq!(pg_snap.tables[0].columns.len(), 0);

    let mut sq_idx = 0usize;
    let sq_parts: Vec<Rows> = vec![
        vec![vec!["t".into(), "CREATE TABLE t (id INT)".into()]], // 0: tables
        vec![
            vec![
                "ghost".into(),
                "c".into(),
                "INT".into(),
                "0".into(),
                String::new(),
                "0".into(),
            ],
            vec![
                "t".into(),
                "hid".into(),
                "INT".into(),
                "0".into(),
                String::new(),
                "1".into(),
            ],
        ], // 1: orphan + hidden column
        vec![
            vec![
                "ghost".into(),
                "0".into(),
                "p".into(),
                "pid".into(),
                "id".into(),
                "NO ACTION".into(),
                "NO ACTION".into(),
            ],
            vec![
                "t".into(),
                "0".into(),
                "p".into(),
                "pid".into(),
                String::new(),
                "NO ACTION".into(),
                "NO ACTION".into(),
            ],
        ], // 2: orphan fk + implicit target column
        vec![vec!["ghost".into(), "i".into(), "CREATE INDEX i".into()]], // 3: orphan index
        vec![],                                                   // 4: views
        vec![],                                                   // 5: triggers
    ];
    let sq_snap = read(Kind::Sqlite, "main", &mut |_| {
        let out = sq_parts.get(sq_idx).cloned().unwrap_or_default();
        sq_idx += 1;
        Ok(out)
    })
    .unwrap();
    assert_eq!(sq_snap.tables[0].columns.len(), 0);
    assert_eq!(sq_snap.tables[0].foreign_keys.len(), 1);
    assert_eq!(
        sq_snap.tables[0].foreign_keys[0].definition,
        "FOREIGN KEY (\"pid\") REFERENCES \"p\""
    );
}
