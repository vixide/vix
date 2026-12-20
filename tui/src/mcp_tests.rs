//! Tests of `vix --mcp`: the root, the host over a session file, the shared DB tools and suggestions.

use super::*;
use crate::app::cov4::temp;

#[test]
fn root_is_the_given_directory_or_the_current_one() {
    let dir = temp("mcp-root");
    assert_eq!(root_for(std::slice::from_ref(&dir)).unwrap(), dir);
    assert_eq!(
        root_for(&[]).unwrap(),
        std::env::current_dir().unwrap(),
        "no argument means the current directory"
    );
}

#[test]
fn serving_a_missing_root_is_an_error() {
    let missing = temp("mcp-missing").join("nope");
    assert!(serve_stdio(&missing).is_err());
}

/// A session file recording `files` open in the workspace at `root`.
fn session_with(dir: &Path, root: &Path, files: &[&str]) -> PathBuf {
    let path = dir.join("session.toml");
    let mut session = crate::session::Session::default();
    session.set_workspace(crate::session::WorkspaceSession {
        root: root.to_string_lossy().into_owned(),
        files: files.iter().map(ToString::to_string).collect(),
        ..crate::session::WorkspaceSession::default()
    });
    session.save_to(&path).unwrap();
    path
}

#[test]
fn open_buffers_come_from_the_saved_session_only() {
    let dir = temp("mcp-session");
    let root = dir.join("ws");
    let path = session_with(&dir, &root, &["/a/one.rs", "/a/two.rs"]);
    let host = ShellHost {
        session_path: Some(path),
    };
    assert_eq!(
        host.open_buffers(&root),
        vec![PathBuf::from("/a/one.rs"), PathBuf::from("/a/two.rs")]
    );
    assert!(
        host.open_buffers(&dir.join("other")).is_empty(),
        "a workspace the session does not know has no buffers"
    );
    let missing = ShellHost {
        session_path: Some(dir.join("absent.toml")),
    };
    assert_eq!(missing.open_buffers(&root), Vec::<PathBuf>::new());
    assert!(
        !dir.join("absent.toml").exists(),
        "reading never creates the session file"
    );
}

#[test]
fn the_db_log_sits_beside_the_session_unless_overridden() {
    let dir = temp("mcp-logpath");
    let beside = McpHost {
        session_path: Some(dir.join("session.toml")),
        ..McpHost::default()
    };
    assert_eq!(beside.db_log(), Some(dir.join(DB_LOG_NAME)));
    let explicit = McpHost {
        session_path: Some(dir.join("session.toml")),
        db_log_path: Some(dir.join("custom.log")),
        ..McpHost::default()
    };
    assert_eq!(explicit.db_log(), Some(dir.join("custom.log")));
}

#[cfg(not(feature = "sql"))]
#[test]
fn without_sql_the_database_tools_are_reported_unavailable() {
    let host = McpHost::default();
    assert!(host.sqlite_schema(Path::new("x.db")).is_none());
    assert!(host.shared_connections().is_none());
    assert!(host.db_tables("c", None).is_none());
    assert!(host.db_describe("c", None, "t").is_none());
    assert!(host.db_query("c", "select 1").is_none());
    // The shell host delegates to the same defaults.
    let shell = ShellHost::default();
    assert!(shell.sqlite_schema(Path::new("x.db")).is_none());
    assert!(shell.shared_connections().is_none());
    assert!(shell.db_tables("c", None).is_none());
    assert!(shell.db_describe("c", None, "t").is_none());
    assert!(shell.db_query("c", "select 1").is_none());
}

#[cfg(feature = "sql")]
mod sql {
    use super::*;
    use crate::settings::Settings;

    /// A `SQLite` file with a parent/child schema and two parent rows.
    fn database(dir: &Path) -> PathBuf {
        let path = dir.join("app.db");
        let url = format!("sqlite://{}?mode=rwc", path.display());
        let mut session = crate::db::session::Session::connect(&url, &[]).unwrap();
        for sql in [
            "CREATE TABLE parent (id INTEGER PRIMARY KEY, name TEXT)",
            "CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id))",
            "CREATE VIEW names AS SELECT name FROM parent",
            "INSERT INTO parent VALUES (1,'alpha'),(2,'beta')",
        ] {
            session.run(sql).unwrap();
        }
        path
    }

    /// A host whose settings share `shared` (and save `saved` too).
    fn host_sharing(dir: &Path, db: &Path, shared: &[&str], saved: &[&str]) -> McpHost {
        let mut settings = Settings::default();
        for name in saved {
            settings
                .db_connections
                .push(crate::db::connect::Connection {
                    name: (*name).to_string(),
                    kind: crate::db::connect::Kind::Sqlite,
                    file: db.to_string_lossy().into_owned(),
                    ..crate::db::connect::Connection::default()
                });
        }
        for name in shared {
            settings.db_mcp_shared.insert((*name).to_string(), true);
        }
        let settings_path = dir.join("config.toml");
        std::fs::write(&settings_path, toml::to_string(&settings).unwrap()).unwrap();
        McpHost {
            session_path: Some(dir.join("session.toml")),
            settings_path: Some(settings_path),
            db_log_path: Some(dir.join("mcp-db.log")),
        }
    }

    fn log_lines(host: &McpHost) -> Vec<serde_json::Value> {
        std::fs::read_to_string(host.db_log().unwrap())
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn sqlite_schema_groups_columns_into_tables_and_views() {
        let dir = temp("mcp-schema");
        let db = database(&dir);
        let tables = McpHost::default()
            .sqlite_schema(&db)
            .expect("sql capability is built")
            .unwrap();
        let parent = tables.iter().find(|t| t.name == "parent").unwrap();
        assert_eq!(
            parent
                .columns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "name"]
        );
        let child = tables.iter().find(|t| t.name == "child").unwrap();
        assert_eq!(child.columns.len(), 2, "one table per object");
        assert_ne!(
            tables.iter().find(|t| t.name == "names").unwrap().kind,
            parent.kind,
            "a view is a different kind of object"
        );
        assert!(
            McpHost::default()
                .sqlite_schema(&dir.join("missing-dir").join("x.db"))
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn only_shared_connections_are_listed_once_each_with_no_secrets() {
        let dir = temp("mcp-list");
        let db = database(&dir);
        let host = host_sharing(&dir, &db, &["app", "dup"], &["app", "hidden", "dup", "dup"]);
        let listed = host.shared_connections().unwrap().unwrap();
        let names: Vec<&str> = listed.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["app", "dup"], "unshared hidden, duplicate once");
        assert_eq!(
            listed[0].database, "app.db",
            "SQLite shows the file name only"
        );
        assert_eq!(listed[0].environment, "local");
        let entries = log_lines(&host);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["tool"], "db_connections");
        assert!(entries[0]["time"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn no_settings_file_shares_nothing_and_a_bad_one_is_an_error() {
        let dir = temp("mcp-nosettings");
        let host = McpHost {
            settings_path: Some(dir.join("config.toml")),
            db_log_path: Some(dir.join("mcp-db.log")),
            ..McpHost::default()
        };
        assert_eq!(host.shared_connections().unwrap().unwrap(), Vec::new());
        assert!(
            !dir.join("config.toml").exists(),
            "a missing config is never created"
        );
        std::fs::write(dir.join("config.toml"), "db_connections = [[[").unwrap();
        let err = host.shared_connections().unwrap().unwrap_err();
        assert!(err.to_string().contains("cannot parse"), "{err}");
        let bad = host.db_tables("app", None).unwrap().unwrap_err();
        assert!(bad.to_string().contains("cannot parse"), "{bad}");
        assert_eq!(
            log_lines(&host).last().unwrap()["tool"],
            "db_tables",
            "a refused call is still logged"
        );
    }

    #[test]
    fn shared_tables_describe_and_query_are_logged_before_they_run() {
        let dir = temp("mcp-tools");
        let db = database(&dir);
        let host = host_sharing(&dir, &db, &["app"], &["app"]);

        let tables = host.db_tables("app", None).unwrap().unwrap();
        assert!(tables.objects.iter().any(|(name, _)| name == "parent"));
        assert!(tables.objects.iter().any(|(name, _)| name == "names"));
        assert!(!tables.truncated);

        let described = host
            .db_describe("app", Some("main"), "parent")
            .unwrap()
            .unwrap();
        assert_eq!(described.table, "parent");
        assert_ne!(described.columns.rows, Vec::<Vec<String>>::new());
        let missing = host
            .db_describe("app", None, "no_such_table")
            .unwrap()
            .unwrap_err();
        assert_ne!(missing.to_string(), "");

        let rows = host
            .db_query("app", "SELECT id, name FROM parent ORDER BY id")
            .unwrap()
            .unwrap();
        assert_eq!(rows.columns, ["id", "name"]);
        assert_eq!(rows.rows, [["1", "alpha"], ["2", "beta"]]);
        let refused = host
            .db_query("app", "DELETE FROM parent")
            .unwrap()
            .unwrap_err();
        assert!(!refused.to_string().is_empty(), "writes are refused");
        let still = host
            .db_query("app", "SELECT count(*) FROM parent")
            .unwrap()
            .unwrap();
        assert_eq!(still.rows, [["2"]], "the refused delete changed nothing");

        let tools: Vec<String> = log_lines(&host)
            .iter()
            .map(|e| e["tool"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            tools,
            [
                "db_tables",
                "db_describe",
                "db_describe",
                "db_query",
                "db_query",
                "db_query"
            ]
        );
        let entries = log_lines(&host);
        assert_eq!(entries[0]["connection"], "app");
        assert_eq!(entries[1]["schema"], "main");
        assert_eq!(entries[1]["table"], "parent");
        assert_eq!(entries[3]["sql"], "SELECT id, name FROM parent ORDER BY id");
    }

    #[test]
    fn an_unshared_or_unknown_connection_is_refused_but_logged() {
        let dir = temp("mcp-refuse");
        let db = database(&dir);
        let host = host_sharing(&dir, &db, &["app"], &["app", "private"]);
        for name in ["private", "ghost"] {
            let err = host.db_query(name, "SELECT 1").unwrap().unwrap_err();
            assert!(
                err.to_string()
                    .contains(&format!("no shared connection named {name}")),
                "{err}"
            );
        }
        let entries = log_lines(&host);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["connection"], "private");
    }

    #[test]
    fn a_call_is_not_run_when_its_log_cannot_be_written() {
        let dir = temp("mcp-nolog");
        let db = database(&dir);
        let mut host = host_sharing(&dir, &db, &["app"], &["app"]);
        // The "log" is a directory, so appending fails.
        host.db_log_path = Some(dir);
        let err = host.db_query("app", "SELECT 1").unwrap().unwrap_err();
        assert!(err.to_string().contains("was not run"), "{err}");
    }

    #[test]
    fn the_log_rotates_at_its_size_limit() {
        let dir = temp("mcp-rotate");
        let db = database(&dir);
        let host = host_sharing(&dir, &db, &["app"], &["app"]);
        let log = host.db_log().unwrap();
        let filler = usize::try_from(DB_LOG_MAX_BYTES).unwrap();
        std::fs::write(&log, "x".repeat(filler)).unwrap();
        host.db_query("app", "SELECT 1").unwrap().unwrap();
        let mut rotated = log.into_os_string();
        rotated.push(".1");
        assert_eq!(
            std::fs::metadata(&rotated).unwrap().len(),
            DB_LOG_MAX_BYTES,
            "the full file moved aside"
        );
        assert_eq!(log_lines(&host).len(), 1, "a fresh log starts");
    }

    #[test]
    fn long_sql_is_clipped_in_the_log_with_an_ellipsis() {
        let short = "SELECT 1";
        assert_eq!(shared::clip(short), short);
        let long = format!("SELECT '{}'", "a".repeat(DB_LOG_SQL_MAX_CHARS));
        let clipped = shared::clip(&long);
        assert_eq!(clipped.chars().count(), DB_LOG_SQL_MAX_CHARS + 1);
        assert!(clipped.ends_with('…'));
        let mut entry = shared::entry("db_query", None);
        shared::note(&mut entry, "sql", None);
        assert!(entry.get("sql").is_none(), "no value, no key");
        assert!(entry.get("connection").is_none());
    }

    #[test]
    fn the_shell_host_delegates_schema_reads_to_the_mcp_host() {
        let dir = temp("mcp-shell");
        let db = database(&dir);
        let shell = ShellHost {
            session_path: Some(dir.join("session.toml")),
        };
        assert!(shell.sqlite_schema(&db).unwrap().is_ok());
    }

    /// The shell host reads the user's own settings, so this only runs
    /// when the config directory is a throwaway one.
    #[test]
    fn the_shell_host_delegates_the_shared_connection_tools_and_refuses_unknown_ones() {
        assert!(vix_fileops::user_dirs::is_isolated());
        let dir = temp("mcp-shell-shared");
        let shell = ShellHost {
            session_path: Some(dir.join("session.toml")),
        };
        // A default config shares nothing.
        assert!(shell.shared_connections().unwrap().is_ok());
        // Unknown connections are refused (and logged beside the session).
        assert!(
            shell
                .db_tables("r4-no-such-connection", None)
                .unwrap()
                .is_err()
        );
        assert!(
            shell
                .db_describe("r4-no-such-connection", Some("main"), "t")
                .unwrap()
                .is_err()
        );
        assert!(
            shell
                .db_query("r4-no-such-connection", "select 1")
                .unwrap()
                .is_err()
        );
        let log = std::fs::read_to_string(dir.join(DB_LOG_NAME)).unwrap();
        let tools: Vec<String> = log
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|v| v["tool"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            tools,
            ["db_connections", "db_tables", "db_describe", "db_query"]
        );
    }

    #[test]
    fn l2_mcp_default_session_log_none_non_utf8_settings_server_conn_and_locale() {
        assert!(vix_fileops::user_dirs::is_isolated());
        let dir = temp("mcp-l2-edges");

        // Default session_path == None calls Session::load_existing().
        let host = McpHost::default();
        let _ = host.open_buffers(&dir);

        // write_db_log with None path returns NotFound.
        assert!(write_db_log(None, &serde_json::json!({})).is_err());

        // load_settings_from with None yields defaults; invalid UTF-8 yields read error.
        assert!(shared::load_settings_from(None).is_ok());
        let bad = dir.join("bad-utf8.toml");
        std::fs::write(&bad, [0xffu8, 0xfe]).unwrap();
        assert!(shared::load_settings_from(Some(bad)).is_err());

        // Non-SQLite shared connection exposes `conn.database`.
        let mut settings = Settings::default();
        settings
            .db_connections
            .push(crate::db::connect::Connection {
                name: "pg".into(),
                kind: crate::db::connect::Kind::Postgres,
                database: "analytics".into(),
                ..Default::default()
            });
        settings.db_mcp_shared.insert("pg".into(), true);
        let listed = shared::list(&settings);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].database, "analytics");
    }
}
