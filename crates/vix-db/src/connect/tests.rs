//! Tests of the parent module, kept in a file of their own (T995).

use super::*;

#[test]
fn redact_url_secret_masks_authority_and_query_secrets() {
    let auth_url = "postgres://joel:sup3rsecret@db.example.com:5432/orders";
    let red = redact_url_secret(&format!("failed for {auth_url}: timeout"), auth_url);
    assert!(!red.contains("sup3rsecret"), "{red}");
    assert!(!red.contains(auth_url), "{red}");

    // Percent-encoded secret echoed decoded by a driver.
    let encoded_url = "postgres://joel:p%40ss@db.example.com:5432/orders";
    let red_enc = redact_url_secret("auth failed for p@ss", encoded_url);
    assert!(!red_enc.contains("p@ss"), "{red_enc}");
    assert!(!red_enc.contains("p%40ss"), "{red_enc}");

    // Query-string credentials in a driver-normalized URL and bare detail text.
    let query_url = "postgres://joel@db.example.com:5432/orders?sslmode=require&password=qsecret&sslpassword=k3ysecret";
    let normalized = "postgresql://joel@db.example.com/orders?sslmode=require&password=qsecret&sslpassword=k3ysecret";
    let red_q = redact_url_secret(
        &format!("connect failed: {normalized}; invalid sslpassword k3ysecret"),
        query_url,
    );
    assert!(!red_q.contains("qsecret"), "{red_q}");
    assert!(!red_q.contains("k3ysecret"), "{red_q}");
    assert!(red_q.contains("sslmode=require"), "{red_q}");

    // IPv6 host without credentials stays intact when it does not match `url`.
    let v6 = "postgres://[::1]:5432/orders";
    assert_eq!(redact_url_secret(v6, auth_url), v6);
}

#[test]
fn production_tls_warning_checks_engine_host_tunnel_and_mode() {
    let pg = |host: &str, sslmode: &str, ssh_host: &str| Connection {
        kind: Kind::Postgres,
        host: host.into(),
        user: "u".into(),
        database: "d".into(),
        sslmode: sslmode.into(),
        ssh_host: ssh_host.into(),
        ..Connection::default()
    };
    for weak in ["", "disable", "allow", "prefer", "require", "verify-ca"] {
        let conn = pg("db.example.com", weak, "");
        assert!(
            needs_tls_hostname_warning(&conn, Environment::Production),
            "expected warning for pg sslmode={weak:?}"
        );
        let msg = tls_hostname_warning(&conn, Environment::Production).unwrap();
        assert!(msg.contains("verify-full"), "{msg}");
        if !weak.is_empty() {
            assert!(msg.contains(weak), "{msg}");
        }
    }
    for strong in ["verify-full", "VERIFY-FULL", " verify-full "] {
        let conn = pg("db.example.com", strong, "");
        assert!(!needs_tls_hostname_warning(&conn, Environment::Production));
        assert_eq!(tls_hostname_warning(&conn, Environment::Production), None);
    }

    let my = |sslmode: &str| Connection {
        kind: Kind::Mysql,
        host: "db.example.com".into(),
        user: "u".into(),
        database: "d".into(),
        sslmode: sslmode.into(),
        ..Connection::default()
    };
    for weak in ["", "DISABLED", "PREFERRED", "REQUIRED", "VERIFY_CA"] {
        let conn = my(weak);
        assert!(
            needs_tls_hostname_warning(&conn, Environment::Production),
            "expected warning for mysql sslmode={weak:?}"
        );
        let msg = tls_hostname_warning(&conn, Environment::Production).unwrap();
        assert!(msg.contains("VERIFY_IDENTITY"), "{msg}");
    }
    for strong in ["VERIFY_IDENTITY", "verify_identity"] {
        assert!(!needs_tls_hostname_warning(
            &my(strong),
            Environment::Production
        ));
    }

    // Local hosts and Unix sockets never warn.
    for local in [
        "",
        "localhost",
        "LOCALHOST.",
        "db.localhost",
        "127.0.0.1",
        "127.0.1.1",
        "::1",
        "[::1]",
        "::ffff:127.0.0.1",
        "/var/run/postgresql",
    ] {
        assert!(is_local_host(local), "expected local: {local:?}");
        assert!(!needs_tls_hostname_warning(
            &pg(local, "require", ""),
            Environment::Production
        ));
    }
    assert!(!is_local_host("db.example.com"));

    // SSH-tunneled connections do not warn.
    assert!(!needs_tls_hostname_warning(
        &pg("db.example.com", "verify-ca", "bastion.example.com"),
        Environment::Production
    ));
    assert!(!needs_tls_hostname_warning(
        &pg("db.example.com", "", "bastion.example.com"),
        Environment::Production
    ));

    // Non-production environments do not warn.
    for env in [
        Environment::Local,
        Environment::Development,
        Environment::Testing,
        Environment::Staging,
    ] {
        assert!(!needs_tls_hostname_warning(
            &pg("db.example.com", "require", ""),
            env
        ));
    }

    // SQLite never warns.
    let sqlite = Connection {
        kind: Kind::Sqlite,
        file: "prod.db".into(),
        ..Connection::default()
    };
    assert!(!needs_tls_hostname_warning(
        &sqlite,
        Environment::Production
    ));
    assert_eq!(recommended_tls_mode(Kind::Sqlite), None);
    assert!(verifies_tls_hostname(Kind::Sqlite, ""));
}

#[test]
fn remote_production_form_save_and_connected_message_warn_on_weak_tls() {
    use crate::{Browser, FORM_SSLMODE, View};
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    let press = |b: &mut Browser, code: KeyCode| {
        b.handle_key(
            KeyEvent::new(code, KeyModifiers::NONE),
            crate::Pages::default(),
        );
    };
    let pg = |sslmode: &str, ssh_host: &str| Connection {
        name: "prod".into(),
        kind: Kind::Postgres,
        host: "db.example.com".into(),
        user: "app".into(),
        database: "orders".into(),
        sslmode: sslmode.into(),
        ssh_host: ssh_host.into(),
        ..Connection::default()
    };
    for weak in ["", "prefer", "require", "verify-ca"] {
        let msg = connected_message(&pg(weak, ""), Environment::Production);
        let warn = tls_hostname_warning(&pg(weak, ""), Environment::Production).unwrap();
        assert!(msg.contains(&warn), "{msg}");
    }
    let ok_msg = connected_message(&pg("verify-full", ""), Environment::Production);
    assert_eq!(ok_msg, t!("msg.db_connected", name = "prod").to_string());

    let mut b = Browser::new(vec![pg("require", "")]);
    b.environments
        .insert("prod".into(), Environment::Production);
    press(&mut b, KeyCode::Char('e'));
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Connections);
    assert_eq!(
        b.message,
        tls_hostname_warning(&pg("require", ""), Environment::Production)
    );

    // Switching to verify-full or adding an SSH host clears the warning.
    press(&mut b, KeyCode::Char('e'));
    b.form.fields[FORM_SSLMODE] = "verify-full".into();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.message, None);

    press(&mut b, KeyCode::Char('e'));
    b.form.fields[FORM_SSLMODE] = "verify-ca".into();
    b.form.fields[8] = "bastion.example.com".into();
    press(&mut b, KeyCode::Enter);
    assert_eq!(b.message, None);
}

#[test]
fn sqlite_url_targets_the_file_and_may_create_it() {
    let conn = Connection {
        name: "app".into(),
        kind: Kind::Sqlite,
        file: "/tmp/app.db".into(),
        ..Connection::default()
    };
    assert_eq!(url(&conn, ""), "sqlite:/tmp/app.db?mode=rwc");
    assert!(!conn.needs_password(), "sqlite never takes a password");
}

#[test]
fn postgres_url_encodes_credentials_and_defaults_the_port() {
    let conn = Connection {
        name: "prod".into(),
        kind: Kind::Postgres,
        host: "db.example.com".into(),
        user: "joel".into(),
        database: "orders".into(),
        ..Connection::default()
    };
    assert_eq!(
        url(&conn, "hunter:2@x"),
        "postgres://joel:hunter%3A2%40x@db.example.com:5432/orders"
    );
    assert_eq!(url(&conn, ""), "postgres://joel@db.example.com:5432/orders");
}

#[test]
fn mysql_url_uses_explicit_port() {
    let conn = Connection {
        name: "local".into(),
        kind: Kind::Mysql,
        host: "localhost".into(),
        port: "3307".into(),
        user: "root".into(),
        database: "test".into(),
        ..Connection::default()
    };
    assert_eq!(url(&conn, "pw"), "mysql://root:pw@localhost:3307/test");
}

#[test]
fn sslmode_is_appended_per_engine_and_omitted_when_empty() {
    // Default (empty) preserves the current behaviour: no TLS query param.
    let mut pg = Connection {
        kind: Kind::Postgres,
        host: "h".into(),
        user: "u".into(),
        database: "d".into(),
        ..Connection::default()
    };
    assert_eq!(url(&pg, ""), "postgres://u@h:5432/d");

    // Postgres renders `sslmode=`.
    pg.sslmode = "verify-full".into();
    assert_eq!(url(&pg, ""), "postgres://u@h:5432/d?sslmode=verify-full");

    // MySQL renders `ssl-mode=`.
    let my = Connection {
        kind: Kind::Mysql,
        host: "h".into(),
        user: "u".into(),
        database: "d".into(),
        sslmode: "VERIFY_IDENTITY".into(),
        ..Connection::default()
    };
    assert_eq!(url(&my, ""), "mysql://u@h:3306/d?ssl-mode=VERIFY_IDENTITY");

    // A tunnelled connection carries the mode through to the local endpoint.
    assert_eq!(
        url_via_local(&pg, "", 55000),
        "postgres://u@127.0.0.1:55000/d?sslmode=verify-full"
    );

    // A crafted value cannot inject extra query parameters.
    pg.sslmode = "require&search_path=evil".into();
    assert_eq!(
        url(&pg, ""),
        "postgres://u@h:5432/d?sslmode=requiresearch_pathevil"
    );
}

#[test]
fn connection_target_summarizes_per_kind() {
    let mut c = Connection {
        kind: Kind::Sqlite,
        file: "a.db".into(),
        ..Connection::default()
    };
    assert_eq!(c.target(), "a.db");
    c.kind = Kind::Postgres;
    c.host = "h".into();
    c.user = "u".into();
    c.database = "d".into();
    assert_eq!(c.target(), "u@h:5432/d");
    assert!(c.needs_password());
}

#[test]
fn connections_are_read_only_until_opted_in() {
    let c = Connection::default();
    assert!(!c.writable, "a fresh connection is read-only by default");
    assert_eq!(c.access_label(), "read-only");
    let w = Connection {
        writable: true,
        ..Connection::default()
    };
    assert_eq!(w.access_label(), "read-write");
}

#[test]
fn read_only_sql_is_per_engine() {
    assert_eq!(
        read_only_sql(Kind::Sqlite, true).as_deref(),
        Some("PRAGMA query_only = ON")
    );
    assert_eq!(
        read_only_sql(Kind::Sqlite, false).as_deref(),
        Some("PRAGMA query_only = OFF")
    );
    assert_eq!(
        read_only_sql(Kind::Postgres, true).as_deref(),
        Some("SET default_transaction_read_only = on")
    );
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
fn kind_cycles_through_all_engines() {
    assert_eq!(Kind::Sqlite.next(), Kind::Postgres);
    assert_eq!(Kind::Postgres.next(), Kind::Mysql);
    assert_eq!(Kind::Mysql.next(), Kind::Sqlite);
}
