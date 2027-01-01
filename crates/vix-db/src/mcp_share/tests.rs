//! Tests of the parent module, kept in a file of their own (T995).

use super::*;

#[test]
fn reads_pass_and_come_back_trimmed() {
    for (sql, statement) in [
        ("select 1", "select 1"),
        ("  SELECT * FROM t;  ", "SELECT * FROM t"),
        (
            "with x as (select 1) select * from x",
            "with x as (select 1) select * from x",
        ),
        ("EXPLAIN SELECT 1", "EXPLAIN SELECT 1"),
        ("explain query plan select 1", "explain query plan select 1"),
        ("SHOW search_path", "SHOW search_path"),
        ("VALUES (1), (2)", "VALUES (1), (2)"),
        ("(select 1) union (select 2)", "(select 1) union (select 2)"),
        ("-- why\nselect 1; -- done", "-- why\nselect 1"),
        (
            "/* c */ select 'drop table t; delete'",
            "/* c */ select 'drop table t; delete'",
        ),
        (
            "select updated_at, into_x from t",
            "select updated_at, into_x from t",
        ),
    ] {
        assert_eq!(check_query(sql).as_deref(), Ok(statement), "{sql}");
    }
}

#[test]
fn everything_else_is_refused_with_a_reason() {
    let cases: &[(&str, Refusal)] = &[
        ("", Refusal::Empty),
        ("  ;  -- nothing", Refusal::Empty),
        ("select 1; select 2", Refusal::Several(2)),
        ("select 1; delete from t", Refusal::Several(2)),
        ("delete from t", Refusal::NotARead("delete".into())),
        ("pragma table_info(t)", Refusal::NotARead("pragma".into())),
        ("call p()", Refusal::NotARead("call".into())),
        ("'select'", Refusal::NotARead("'".into())),
        ("explain analyze select 1", Refusal::Analyze),
        ("EXPLAIN (ANALYZE, BUFFERS) SELECT 1", Refusal::Analyze),
        ("explain analyse select 1", Refusal::Analyze),
        (
            "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
            Refusal::Write("delete".into()),
        ),
        (
            "with x as (select 1) delete from t",
            Refusal::Write("delete".into()),
        ),
        (
            "select * from t for update",
            Refusal::Write("update".into()),
        ),
        (
            "select * into backup from t",
            Refusal::Keyword("into".into()),
        ),
        (
            "select * from t into outfile '/tmp/x'",
            Refusal::Keyword("into".into()),
        ),
        (
            "select * from t for share",
            Refusal::Keyword("share".into()),
        ),
        (
            "select * from t lock in share mode",
            Refusal::Keyword("lock".into()),
        ),
        ("select 1 /* ; */ ; commit", Refusal::Several(2)),
    ];
    for (sql, why) in cases {
        assert_eq!(check_query(sql).as_ref(), Err(why), "{sql}");
        assert_ne!(why.to_string(), "");
    }
}

#[test]
fn every_engine_opens_read_only_with_a_thirty_second_timeout() {
    assert_eq!(
        opening_sql(Kind::Sqlite),
        ["PRAGMA query_only = ON", "BEGIN"]
    );
    assert_eq!(
        opening_sql(Kind::Postgres),
        [
            "SET default_transaction_read_only = on",
            "START TRANSACTION READ ONLY",
            "SET LOCAL statement_timeout = '30s'",
        ]
    );
    assert_eq!(
        opening_sql(Kind::Mysql),
        [
            "SET SESSION TRANSACTION READ ONLY",
            "START TRANSACTION READ ONLY",
            "SET SESSION MAX_EXECUTION_TIME = 30000",
        ]
    );
    assert_eq!(CLOSING_SQL, "ROLLBACK");
    assert_eq!(STATEMENT_TIMEOUT_SECS, 30);
    // Both server timeouts say the same thing.
    assert_eq!(STATEMENT_TIMEOUT_SECS * 1000, 30_000);
}

#[test]
fn urls_open_sqlite_read_only_and_servers_through_the_tunnel() {
    let sqlite = Connection {
        kind: Kind::Sqlite,
        file: "/data/app.db".into(),
        ..Connection::default()
    };
    assert_eq!(
        connection_url(&sqlite, "", None),
        "sqlite:/data/app.db?mode=ro"
    );
    let pg = Connection {
        kind: Kind::Postgres,
        host: "db.example.com".into(),
        user: "u".into(),
        database: "d".into(),
        ..Connection::default()
    };
    assert_eq!(
        connection_url(&pg, "pw", None),
        "postgres://u:pw@db.example.com:5432/d"
    );
    assert_eq!(
        connection_url(&pg, "pw", Some(6000)),
        "postgres://u:pw@127.0.0.1:6000/d"
    );
}

#[test]
fn a_server_without_a_stored_password_is_refused_not_prompted() {
    // Tests never opt into the OS keyring (T639), so this finds nothing.
    let pg = Connection {
        name: "vix-test-t783-no-password".into(),
        kind: Kind::Postgres,
        host: "db.invalid".into(),
        ..Connection::default()
    };
    assert!(matches!(
        password(&pg),
        Err(ShareError::NeedsPassword { connection }) if connection == pg.name
    ));
    assert!(matches!(
        query(&pg, "select 1"),
        Err(ShareError::NeedsPassword { .. })
    ));
    // A refusal comes first: nothing is opened for a write.
    assert!(matches!(
        query(&pg, "delete from t"),
        Err(ShareError::Refused(_))
    ));
    let with_command = Connection {
        password_command: "printf s3cret".into(),
        ..pg
    };
    assert_eq!(password(&with_command).unwrap(), "s3cret");
}

#[test]
fn default_schemas_per_engine() {
    let names = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(default_schema(Kind::Sqlite, &[]), "main");
    assert_eq!(
        default_schema(Kind::Postgres, &names(&["app", "public"])),
        "public"
    );
    assert_eq!(default_schema(Kind::Postgres, &names(&["app"])), "app");
    assert_eq!(default_schema(Kind::Postgres, &[]), "public");
    assert_eq!(default_schema(Kind::Mysql, &names(&["shop"])), "shop");
}

/// A scratch `SQLite` file with `n` rows in `items`.
fn sqlite(name: &str, n: usize) -> Connection {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-db-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("app.db");
    let url = format!("sqlite:{}?mode=rwc", file.display());
    let mut seed = session::Session::connect(&url, &[]).unwrap();
    seed.run("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);")
        .unwrap();
    seed.run("CREATE INDEX items_name ON items(name);").unwrap();
    seed.run("CREATE VIEW names AS SELECT name FROM items;")
        .unwrap();
    for i in 0..n {
        seed.run(&format!("INSERT INTO items (name) VALUES ('item {i}');"))
            .unwrap();
    }
    drop(seed);
    Connection {
        name: "app".into(),
        kind: Kind::Sqlite,
        file: file.to_string_lossy().into_owned(),
        ..Connection::default()
    }
}

#[test]
fn sqlite_reads_are_capped_and_writes_never_land() {
    let conn = sqlite("cap", ROW_LIMIT + 5);
    let before = std::fs::read(&conn.file).unwrap();
    let rows = query(&conn, "select id, name from items order by id").unwrap();
    assert_eq!(rows.columns, ["id", "name"]);
    assert_eq!(rows.rows.len(), ROW_LIMIT);
    assert!(rows.truncated);
    assert_eq!(rows.rows[0], ["1", "item 0"]);
    let few = query(&conn, "select count(*) as n from items").unwrap();
    assert_eq!(few.rows, [["105"]]);
    assert!(!few.truncated);
    // Bypassing the allowlist, the engine still refuses a write.
    let mut read = ReadOnly::open(&conn).unwrap();
    assert!(matches!(
        read.query("DELETE FROM items", ROW_LIMIT),
        Err(ShareError::Query(_))
    ));
    read.finish();
    assert_eq!(std::fs::read(&conn.file).unwrap(), before);
    // A missing file is not created.
    let missing = Connection {
        file: format!("{}.missing", conn.file),
        ..conn
    };
    assert!(matches!(
        query(&missing, "select 1"),
        Err(ShareError::Connect(_))
    ));
    assert!(!std::path::Path::new(&missing.file).exists());
}

/// `db_query` reads columns `Any` used to reject by declared type (T787).
#[test]
fn sqlite_query_reads_boolean_date_and_json_columns() {
    let conn = sqlite("typed", 0);
    let mut seed =
        session::Session::connect(&format!("sqlite:{}?mode=rwc", conn.file), &[]).unwrap();
    seed.run("CREATE TABLE typed (done BOOLEAN, at DATETIME, doc JSON);")
        .unwrap();
    seed.run("INSERT INTO typed VALUES (TRUE, '2026-11-08 10:15:00', '[1]');")
        .unwrap();
    drop(seed);
    let rows = query(&conn, "select done, at, doc from typed").unwrap();
    assert_eq!(rows.rows, [["1", "2026-11-08 10:15:00", "[1]"]]);
}

#[test]
fn sqlite_tables_and_describe_read_the_catalog() {
    let conn = sqlite("catalog", 1);
    let t = tables(&conn, None).unwrap();
    assert_eq!(t.schema, "main");
    assert_eq!(t.schemas, ["main"]);
    assert_eq!(
        t.objects,
        [
            ("items".to_string(), "table".to_string()),
            ("names".to_string(), "view".to_string())
        ]
    );
    let other = tables(&conn, Some("elsewhere")).unwrap();
    assert_eq!(other.objects.len(), 0);
    let d = describe(&conn, None, "items").unwrap();
    assert_eq!(d.columns.rows.len(), 2);
    assert_eq!(d.primary_key.rows, [["id"]]);
    assert_eq!(d.indexes.rows.len(), 1);
    assert!(d.constraints.rows[0][1].contains("CREATE TABLE items"));
    assert!(matches!(
        describe(&conn, None, "nope"),
        Err(ShareError::NoSuchTable { .. })
    ));
}

#[test]
fn sharing_toggles_both_ways() {
    assert_eq!(Sharing::Private.toggled(), Sharing::Shared);
    assert_eq!(Sharing::Shared.toggled(), Sharing::Private);
    assert!(Sharing::Shared.is_shared() && !Sharing::Private.is_shared());
}

#[test]
fn a_mysql_catalog_without_schemas_uses_the_empty_name() {
    assert_eq!(default_schema(Kind::Mysql, &[]), "");
}

#[test]
fn every_share_error_explains_itself_and_chains_its_cause() {
    let errors = [
        (ShareError::from(Refusal::Empty), None),
        (
            ShareError::NeedsPassword {
                connection: "prod".into(),
            },
            Some("connection prod needs a password"),
        ),
        (
            ShareError::Tunnel(tunnel::TunnelError::Timeout),
            Some("SSH tunnel failed:"),
        ),
        (
            ShareError::Connect("nope".into()),
            Some("cannot connect: nope"),
        ),
        (ShareError::Query("syntax".into()), Some("syntax")),
        (ShareError::Timeout, Some("ran longer than")),
        (
            ShareError::NoSuchTable {
                schema: String::new(),
                table: "t".into(),
            },
            Some("no table or view named t"),
        ),
        (
            ShareError::NoSuchTable {
                schema: "s".into(),
                table: "t".into(),
            },
            Some("no table or view named t in schema s"),
        ),
        (
            ShareError::Runtime(std::io::Error::other("no threads")),
            Some("cannot start the database runtime: no threads"),
        ),
    ];
    for (error, expected) in &errors {
        let text = error.to_string();
        assert_ne!(text, "");
        if let Some(expected) = expected {
            assert!(text.contains(expected), "{text}");
        }
    }
    let chained: Vec<bool> = errors
        .iter()
        .map(|(e, _)| std::error::Error::source(e).is_some())
        .collect();
    assert_eq!(
        chained,
        [true, false, true, false, false, false, false, false, true]
    );
}

#[test]
fn an_unopenable_sqlite_file_is_a_connect_error_and_a_refusal_comes_first() {
    let missing = Connection {
        name: "gone".into(),
        kind: Kind::Sqlite,
        file: "/no/such/dir/app.db".into(),
        ..Connection::default()
    };
    assert!(matches!(
        query(&missing, "select 1"),
        Err(ShareError::Connect(_))
    ));
    assert!(matches!(
        tables(&missing, None),
        Err(ShareError::Connect(_))
    ));
    assert!(matches!(
        query(&missing, "delete from t"),
        Err(ShareError::Refused(Refusal::NotARead(_)))
    ));
}

#[test]
fn check_query_blocks_dollar_quote_mysql_backslash_and_executable_comment_bypasses() {
    // PostgreSQL dollar-quoted apostrophe must not hide a trailing statement.
    assert!(matches!(
        check_query(
            "SELECT $$'$$; ROLLBACK; SET default_transaction_read_only = off; DROP TABLE t; -- '"
        ),
        Err(Refusal::Several(_))
    ));
    assert!(matches!(
        check_query("SELECT $tag$'$tag$; DROP TABLE t; -- '"),
        Err(Refusal::Several(_))
    ));
    // MySQL backslash-escaped quote must not hide a second statement or INTO OUTFILE.
    assert!(matches!(
        check_query(r"SELECT '\' '; DROP TABLE t; -- '"),
        Err(Refusal::Several(_))
    ));
    assert!(matches!(
        check_query(r"SELECT '\' ' INTO OUTFILE '/tmp/pwn' -- '"),
        Err(Refusal::Keyword(_))
    ));
    // PostgreSQL standard string ending in `\` must not hide a second statement.
    assert!(matches!(
        check_query(r"SELECT '\'; DROP TABLE t; -- '"),
        Err(Refusal::Several(_))
    ));
    // MySQL executable comments are live SQL and must not hide keywords.
    assert!(matches!(
        check_query("SELECT /*!50000 1; DROP TABLE t */"),
        Err(Refusal::Several(_))
    ));
    assert!(matches!(
        check_query("SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */"),
        Err(Refusal::Keyword(_))
    ));
    // Benign dollar-quoted literal without extra statements still passes.
    assert!(check_query("SELECT $$hello world$$").is_ok());
}

#[test]
fn hash_comments_and_nested_comments_follow_the_engine() {
    // T-audit: PostgreSQL's `#` is an operator, so it must not hide a
    // second statement that ends the read-only transaction.
    let hash = "SELECT 1 # 1; ROLLBACK; SET default_transaction_read_only = off; DROP TABLE t";
    assert_eq!(
        check_query_for(hash, Kind::Postgres),
        Err(Refusal::Several(4))
    );
    assert!(check_query(hash).is_err());
    assert!(check_query_for(hash, Kind::Sqlite).is_err());
    assert_eq!(
        check_query_for("SELECT 1 # done", Kind::Mysql).as_deref(),
        Ok("SELECT 1 # done")
    );
    assert!(check_query_for("SELECT j #> '{a}', j #>> '{b}' FROM t", Kind::Postgres).is_ok());
    // MySQL and SQLite comments do not nest.
    let nested = "SELECT 1 /* /* */; DROP TABLE t; */";
    assert_eq!(
        check_query_for(nested, Kind::Mysql),
        Err(Refusal::Several(3))
    );
    assert!(check_query_for(nested, Kind::Sqlite).is_err());
    assert!(check_query(nested).is_err());
    assert!(check_query_for(nested, Kind::Postgres).is_ok());
    // Identifier, quoting and parameter rules of each engine.
    for (sql, kind) in [
        (
            "SELECT 1 AS a$$; ROLLBACK; DROP TABLE t; --$$",
            Kind::Postgres,
        ),
        ("SELECT $1$$ ' $$; DROP TABLE t; -- '", Kind::Postgres),
        ("SELECT 1--1; DROP TABLE t", Kind::Mysql),
        ("SELECT \"\\\" \"; DROP TABLE t; -- \"", Kind::Mysql),
        ("SELECT `'`; DROP TABLE t; -- '", Kind::Mysql),
        ("SELECT 1 /*!99999 ' */; DROP TABLE t; -- '", Kind::Mysql),
        ("SELECT /*!1 1 */*1; DROP TABLE t; -- */", Kind::Mysql),
        ("SELECT [']; DROP TABLE t; -- ']", Kind::Sqlite),
        ("SELECT `'`; DROP TABLE t; -- '", Kind::Sqlite),
        ("SELECT $a(');DROP/**/TABLE/**/t;--')", Kind::Sqlite),
    ] {
        assert!(check_query_for(sql, kind).is_err(), "{kind:?}: {sql}");
        assert!(check_query(sql).is_err(), "{sql}");
    }
    // A dollar-quoted body's words count.
    assert_eq!(
        check_query_for("SELECT $$delete$$", Kind::Postgres),
        Err(Refusal::Write("delete".into()))
    );
}

#[test]
fn mysql_catalog_queries_escape_backslashes() {
    let detail = catalog::detail_sql(
        Kind::Mysql,
        catalog::Detail::Columns,
        "s",
        r"t\' UNION SELECT 1 -- ",
    );
    // The hex bytes of the name, which no `sql_mode` reads differently.
    let hex = |s: &str| {
        s.bytes().fold(String::new(), |mut out, b| {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
            out
        })
    };
    let union = format!("_utf8mb4 X'{}'", hex(r"t\' UNION SELECT 1 -- "));
    assert!(detail.contains(&union), "{detail}");
    let pk = catalog::primary_key_sql(Kind::Mysql, "s", r"t\' OR 1=1 -- ");
    let or = format!("_utf8mb4 X'{}'", hex(r"t\' OR 1=1 -- "));
    assert!(pk.contains(&or), "{pk}");
}

#[test]
fn check_query_handles_empty_unclosed_nested_comments_and_mysql_exec_comments() {
    assert!(matches!(
        check_query("   -- comment only"),
        Err(Refusal::Empty)
    ));
    assert!(matches!(
        check_query("SELECT /* unclosed"),
        Err(Refusal::NotARead(_))
    ));
    // A comment to PostgreSQL and SQLite, and to MySQL when version-gated.
    assert_eq!(check_query("/*! SELECT 1 */"), Err(Refusal::Empty));
    // Nested PostgreSQL block comment inside a SELECT passes cleanly.
    assert!(check_query("SELECT /* outer /* inner */ still comment */ 1").is_ok());
    let mysql = Connection {
        name: "my".into(),
        kind: Kind::Mysql,
        host: "127.0.0.1".into(),
        user: "root".into(),
        database: "app".into(),
        ..Connection::default()
    };
    assert!(matches!(
        describe(&mysql, None, "items"),
        Err(ShareError::NeedsPassword { .. })
    ));
    // Leading nested block comment with no SQL keyword hits `Refusal::Empty` and nested depth.
    assert!(matches!(
        check_query("/* outer /* inner */ */   "),
        Err(Refusal::Empty)
    ));
    // An expired deadline abandons the connection and returns `ShareError::Timeout`.
    let conn = sqlite("dropped-conn", 1);
    let mut ro = ReadOnly::open(&conn).unwrap();
    ro.deadline = tokio::time::Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(tokio::time::Instant::now);
    assert!(matches!(ro.query("SELECT 1", 10), Err(ShareError::Timeout)));
    // A second query on the already-abandoned handle also reports `ShareError::Timeout`.
    assert!(matches!(ro.query("SELECT 1", 10), Err(ShareError::Timeout)));
    ro.finish();
}
