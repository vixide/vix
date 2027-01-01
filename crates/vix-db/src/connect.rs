//! Database connections: the saved-connection model and connection URLs.
//!
//! A [`Connection`] holds everything needed to reach a database *except* the
//! password — passwords are never serialized; the host prompts for one at
//! connect time and keeps it only in memory. [`url`] renders the connection
//! (plus that in-memory password) as the `sqlite:` / `postgres:` / `mysql:`
//! URL that [`crate::session`] hands to the engine's sqlx driver.
//!
//! The [`Connection`], [`Kind`] and [`Environment`] types themselves are defined in the
//! `vix-settings` crate (they are persisted in the settings file) and
//! re-exported here so the rest of this crate keeps a `connect::` path. This
//! module only adds the DB-specific URL and read-only-pragma logic on top.
//! The secret-sourcing side (password commands, keyring) lives in
//! [`crate::secret`]; SSH forwarding in [`crate::tunnel`]. See
//! `crates/vix-db/spec/index.md`.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::fmt::Write as _;

pub use vix_settings::{Connection, Environment, Kind};

/// The sqlx connection URL for `conn`. The password appears only in this
/// in-memory string, percent-encoded alongside the user; it is never written
/// anywhere. `SQLite` uses `mode=rwc` so a fresh path creates the file, like
/// the `sqlite3` CLI would.
///
/// An empty `conn.port` falls back to the engine's default port. The
/// database name and the `SQLite` file path are inserted verbatim (they are
/// not percent-encoded), so a name containing `?` or `#` would alter the URL.
///
/// # Examples
///
/// ```
/// use vix_db::connect::{url, Connection, Kind};
/// let conn = Connection {
///     kind: Kind::Postgres,
///     host: "db.example.com".into(),
///     user: "joel".into(),
///     database: "orders".into(),
///     ..Connection::default()
/// };
/// assert_eq!(
///     url(&conn, "p@ss"),
///     "postgres://joel:p%40ss@db.example.com:5432/orders"
/// );
/// ```
#[must_use]
pub fn url(conn: &Connection, password: &str) -> String {
    server_url(conn, password, &conn.host, {
        if conn.port.is_empty() {
            conn.kind.default_port()
        } else {
            &conn.port
        }
    })
}

/// Like [`url`], but pointed at `127.0.0.1:local_port` — the local end of an
/// SSH tunnel (see [`crate::tunnel`]). Server engines only.
///
/// For `SQLite` there is nothing to forward, so the result equals [`url`]'s.
/// Everything else (credentials, database, TLS mode) is carried through
/// unchanged; only the host and port are replaced.
#[must_use]
pub fn url_via_local(conn: &Connection, password: &str, local_port: u16) -> String {
    let port = local_port.to_string();
    server_url(conn, password, "127.0.0.1", &port)
}

/// Build the server (`postgres` / `mysql`) URL against an explicit `host` and
/// `port`; `SQLite` ignores both and targets its file. Shared by [`url`] and
/// [`url_via_local`] so the credential/TLS encoding exists exactly once.
fn server_url(conn: &Connection, password: &str, host: &str, port: &str) -> String {
    match conn.kind {
        Kind::Sqlite => crate::catalog::sqlite_url(&conn.file, "rwc"),
        Kind::Postgres | Kind::Mysql => {
            let scheme = if conn.kind == Kind::Postgres {
                "postgres"
            } else {
                "mysql"
            };
            // Encode user and password with NON_ALPHANUMERIC so `:`, `@`, `/`
            // and friends in a credential can never be read as URL structure.
            let user = utf8_percent_encode(&conn.user, NON_ALPHANUMERIC);
            let auth = if password.is_empty() {
                user.to_string()
            } else {
                format!("{user}:{}", utf8_percent_encode(password, NON_ALPHANUMERIC))
            };
            let mut url = format!("{scheme}://{auth}@{host}:{port}/{}", conn.database);
            // Restrict the TLS mode to the alphabet its known values use
            // (`require`, `verify-full`, `VERIFY_IDENTITY`, …); this preserves
            // hyphens/underscores while preventing a crafted value from injecting
            // extra query parameters (`&`, `=`) into the URL.
            let value: String = conn
                .sslmode
                .trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !value.is_empty() {
                // Postgres reads `sslmode`; sqlx-mysql reads `ssl-mode`.
                let key = if conn.kind == Kind::Postgres {
                    "sslmode"
                } else {
                    "ssl-mode"
                };
                let _ = write!(url, "?{key}={value}");
            }
            url
        }
    }
}

/// The statement that puts a session into (or out of) read-only mode at the
/// database level, or `None` for an engine without a session-level switch
/// (every engine supported today has one).
///
/// `SQLite`'s `query_only` pragma, `PostgreSQL`'s
/// `default_transaction_read_only` and `MySQL`'s session transaction access
/// mode (which covers autocommitted statements) make the server itself reject
/// writes — defense in depth behind the workbench's client-side guard, and the
/// boundary for what that guard cannot see, such as a function that writes.
/// None of them changes a transaction already open.
///
/// The returned statement is meant to be run on the live session right after
/// connect and whenever the user toggles write mode (F8).
///
/// # Examples
///
/// ```
/// use vix_db::connect::{read_only_sql, Kind};
/// assert_eq!(
///     read_only_sql(Kind::Sqlite, true).as_deref(),
///     Some("PRAGMA query_only = ON")
/// );
/// assert_eq!(
///     read_only_sql(Kind::Mysql, true).as_deref(),
///     Some("SET SESSION TRANSACTION READ ONLY")
/// );
/// ```
#[must_use]
pub fn read_only_sql(kind: Kind, read_only: bool) -> Option<String> {
    match kind {
        Kind::Sqlite => Some(format!(
            "PRAGMA query_only = {}",
            if read_only { "ON" } else { "OFF" }
        )),
        Kind::Postgres => Some(format!(
            "SET default_transaction_read_only = {}",
            if read_only { "on" } else { "off" }
        )),
        Kind::Mysql => Some(format!(
            "SET SESSION TRANSACTION READ {}",
            if read_only { "ONLY" } else { "WRITE" }
        )),
    }
}

/// URL query parameter names whose values carry credentials or tokens and must
/// never appear in user-facing errors or logs (T1076).
const SECRET_QUERY_KEYS: &[&str] = &[
    "password",
    "sslpassword",
    "pass",
    "pwd",
    "passphrase",
    "secret",
    "token",
    "access_token",
    "api_key",
];

/// Best-effort percent decoder for redaction matching: valid `%XX` escapes are
/// decoded and invalid sequences are preserved verbatim so malformed input
/// never disables redaction.
fn decode_percent_lossy(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.as_bytes().iter().copied();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let mut look = bytes.clone();
            let hex = |c: u8| char::from(c).to_digit(16);
            if let (Some(hi), Some(lo)) = (look.next().and_then(hex), look.next().and_then(hex))
                && let Some(decoded) = hi
                    .checked_mul(16)
                    .and_then(|high| high.checked_add(lo))
                    .and_then(|v| u8::try_from(v).ok())
            {
                let _ = bytes.next();
                let _ = bytes.next();
                out.push(decoded);
                continue;
            }
        }
        out.push(b);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `key` names a secret URL query parameter (case-insensitive, after
/// best-effort percent decoding).
fn is_secret_query_key(key: &str) -> bool {
    let decoded = decode_percent_lossy(key);
    SECRET_QUERY_KEYS
        .iter()
        .any(|k| decoded.eq_ignore_ascii_case(k))
}

/// Mask inline `scheme://user:secret@host` authority passwords anywhere in
/// `text`, even if a driver normalized or rewrote the URL before reporting it.
fn scrub_inline_authority(text: &str) -> String {
    let mut rest = text;
    let mut out = String::with_capacity(text.len());
    while let Some((before, after)) = rest.split_once("://") {
        out.push_str(before);
        out.push_str("://");
        let (authority, tail) =
            match after.find(['/', '?', '#', ' ', '\t', '\n', '\r', '"', '\'', ')']) {
                Some(idx) => match (after.get(..idx), after.get(idx..)) {
                    (Some(a), Some(t)) => (a, t),
                    _ => (after, ""),
                },
                None => (after, ""),
            };
        if let Some((userinfo, hostport)) = authority.rsplit_once('@')
            && let Some((user, pw)) = userinfo.split_once(':')
            && !pw.is_empty()
        {
            out.push_str(user);
            out.push_str(":<redacted>@");
            out.push_str(hostport);
        } else {
            out.push_str(authority);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Mask inline secret query parameter values (`?password=…`, `&sslpassword=…`,
/// …) anywhere in `text`.
fn scrub_inline_query_secrets(text: &str) -> String {
    let mut rest = text;
    let mut out = String::with_capacity(text.len());
    while let Some(pos) = rest.find(['?', '&']) {
        let Some(before) = rest.get(..pos) else {
            break;
        };
        let Some(from_delim) = rest.get(pos..) else {
            break;
        };
        out.push_str(before);
        let mut chars = from_delim.chars();
        let Some(delim) = chars.next() else {
            break;
        };
        out.push(delim);
        let after_delim = chars.as_str();
        let (pair, tail) =
            match after_delim.find(['&', '#', ' ', '\t', '\n', '\r', '"', '\'', ')', '>']) {
                Some(idx) => match (after_delim.get(..idx), after_delim.get(idx..)) {
                    (Some(p), Some(t)) => (p, t),
                    _ => (after_delim, ""),
                },
                None => (after_delim, ""),
            };
        if let Some((key, value)) = pair.split_once('=')
            && is_secret_query_key(key)
            && !value.is_empty()
        {
            out.push_str(key);
            out.push_str("=<redacted>");
        } else {
            out.push_str(pair);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Collect every non-empty secret value from `url` — the authority password
/// and any secret query parameter — in both raw and best-effort
/// percent-decoded form, longest first so shorter substrings do not leave
/// partial tails unredacted.
fn collect_url_secrets(url: &str) -> Vec<String> {
    let mut secrets: Vec<String> = Vec::new();
    let mut push = |raw: &str| {
        if raw.is_empty() {
            return;
        }
        let raw_owned = raw.to_string();
        if !secrets.contains(&raw_owned) {
            secrets.push(raw_owned);
        }
        let decoded = decode_percent_lossy(raw);
        if !decoded.is_empty() && !secrets.contains(&decoded) {
            secrets.push(decoded);
        }
    };
    if let Some((_, after_scheme)) = url.split_once("://") {
        let authority = after_scheme
            .split(['/', '?', '#'])
            .next()
            .unwrap_or(after_scheme);
        if let Some((userinfo, _)) = authority.rsplit_once('@')
            && let Some((_, pw)) = userinfo.split_once(':')
        {
            push(pw);
        }
    }
    if let Some((_, query_and_frag)) = url.split_once('?') {
        let query = query_and_frag.split('#').next().unwrap_or(query_and_frag);
        for pair in query.split('&') {
            if let Some((key, value)) = pair.split_once('=')
                && is_secret_query_key(key)
            {
                push(value);
            }
        }
    }
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets
}

/// Remove credentials and secret query parameters from a connection error
/// before it reaches the UI or a log (T1076).
///
/// Replaces verbatim occurrences of `url` with `<database-url>`, masks inline
/// `scheme://user:secret@host` authority passwords and secret query parameters
/// (`password`, `sslpassword`, `pass`, `pwd`, `passphrase`, `secret`, `token`,
/// `access_token`, `api_key`, case-insensitively), and scrubs bare occurrences
/// of every secret extracted from `url` in both percent-encoded and decoded
/// form.
#[must_use]
pub fn redact_url_secret(msg: &str, url: &str) -> String {
    let mut out = if url.is_empty() {
        msg.to_string()
    } else {
        msg.replace(url, "<database-url>")
    };
    out = scrub_inline_authority(&out);
    out = scrub_inline_query_secrets(&out);
    for secret in collect_url_secrets(url) {
        out = out.replace(&secret, "<redacted>");
    }
    out
}

/// The TLS mode name that verifies the server hostname for `kind`, or `None`
/// for `SQLite`.
#[must_use]
pub fn recommended_tls_mode(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Postgres => Some("verify-full"),
        Kind::Mysql => Some("VERIFY_IDENTITY"),
        Kind::Sqlite => None,
    }
}

/// Whether `sslmode` instructs `kind`'s driver to verify the server hostname.
///
/// `PostgreSQL` requires `verify-full`; `MySQL` requires `VERIFY_IDENTITY`;
/// `SQLite` is local and never uses TLS.
#[must_use]
pub fn verifies_tls_hostname(kind: Kind, sslmode: &str) -> bool {
    match kind {
        Kind::Sqlite => true,
        Kind::Postgres => sslmode.trim().eq_ignore_ascii_case("verify-full"),
        Kind::Mysql => sslmode.trim().eq_ignore_ascii_case("verify_identity"),
    }
}

/// Whether `host` refers to the local machine or a Unix domain socket path.
///
/// Empty hosts, paths starting with `/`, `localhost` (and `*.localhost`),
/// `127.0.0.0/8`, `::1`, and IPv4-mapped loopback addresses are treated as
/// local.
#[must_use]
pub fn is_local_host(host: &str) -> bool {
    let trimmed = host.trim();
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    if bare.is_empty() || bare.starts_with('/') {
        return true;
    }
    let no_dot = bare.trim_end_matches('.');
    if no_dot.eq_ignore_ascii_case("localhost")
        || no_dot.to_ascii_lowercase().ends_with(".localhost")
    {
        return true;
    }
    match bare.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.is_loopback(),
        Ok(std::net::IpAddr::V6(v6)) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
        Err(_) => false,
    }
}

/// Whether `conn` in `env` should warn that TLS does not verify the remote
/// server hostname (T1076).
///
/// Returns `true` only for remote, non-tunneled `PostgreSQL` or `MySQL`
/// connections in [`Environment::Production`] whose `sslmode` does not pass
/// [`verifies_tls_hostname`].
#[must_use]
pub fn needs_tls_hostname_warning(conn: &Connection, env: Environment) -> bool {
    env.is_production()
        && matches!(conn.kind, Kind::Postgres | Kind::Mysql)
        && !crate::tunnel::wanted(conn)
        && !is_local_host(&conn.host)
        && !verifies_tls_hostname(conn.kind, &conn.sslmode)
}

/// Localized warning message when `conn` in `env` connects to a remote
/// production server without hostname-verifying TLS, or `None` when safe or
/// not applicable (T1076).
#[must_use]
pub fn tls_hostname_warning(conn: &Connection, env: Environment) -> Option<String> {
    if !needs_tls_hostname_warning(conn, env) {
        return None;
    }
    let recommended = recommended_tls_mode(conn.kind)?;
    let mode = conn.sslmode.trim();
    if mode.is_empty() {
        Some(t!("msg.db_tls_unverified_default", recommended = recommended).to_string())
    } else {
        Some(
            t!(
                "msg.db_tls_unverified",
                mode = mode,
                recommended = recommended
            )
            .to_string(),
        )
    }
}

/// Status message shown after a workbench connection opens, appending a TLS
/// hostname-verification warning for remote production connections (T1076).
pub(crate) fn connected_message(conn: &Connection, env: Environment) -> String {
    let connected = t!("msg.db_connected", name = conn.name);
    match tls_hostname_warning(conn, env) {
        Some(warning) => format!("{connected} — {warning}"),
        None => connected.to_string(),
    }
}

/// Post-connect warning shared by the workbench and schema compare (T1076):
/// reports a keyring-save failure first (T545), otherwise warns if `env` is
/// `Some` and a remote production connection lacks hostname-verifying TLS.
pub(crate) fn post_connect_warning(
    conn: &Connection,
    env: Option<Environment>,
    typed_password: &str,
) -> Option<String> {
    if conn.store_keyring
        && !typed_password.is_empty()
        && !crate::secret::store(conn, typed_password)
    {
        return Some(t!("msg.db_keyring_save_failed").to_string());
    }
    env.and_then(|e| tls_hostname_warning(conn, e))
}

#[cfg(test)]
mod tests {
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
}
