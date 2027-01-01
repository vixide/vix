//! The read-only guard (T1160): one reader that says what a statement may do,
//! shared by the workbench's read-only mode and write confirmation and by MCP
//! `db_query` ([`crate::mcp_share::check_query_for`]).
//!
//! It **fails closed**: [`access`] answers [`Access::Write`] unless the text is
//! provably a read, transaction control or a setting from a short safe list,
//! for the connection's engine and under every way that engine may read the
//! text ([`Lexer::all_for`]). It is a lexical reader, not an SQL parser: it
//! cannot know what a server function does, so the server's own read-only
//! session ([`crate::connect::read_only_sql`]) and the database role stay the
//! boundary for that. Owning spec: `crates/vix-db/spec/index.md`.
//!
//! The module also finds an `UPDATE` or `DELETE` without a `WHERE`
//! ([`changes_every_row`]), which always asks (T1170).

use crate::connect::Kind;
use crate::editor::{self, Class, Lexer};

/// What a statement may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    /// Provably changes nothing.
    Read,
    /// Transaction control that keeps the session's access mode.
    Transaction,
    /// A session setting from the safe list.
    Setting,
    /// Anything else, including everything not recognized.
    Write,
}

/// Server functions that change data, settings or other sessions though they
/// are called from a `SELECT`. Not a complete list (a user's own function can
/// do anything): the server's read-only session and the database role are the
/// boundary. `set_config` matters most, as it can switch that session off.
const ACTING_FUNCTIONS: &[&str] = &[
    "set_config",
    "nextval",
    "setval",
    "pg_terminate_backend",
    "pg_cancel_backend",
    "pg_reload_conf",
    "pg_rotate_logfile",
    "dblink",
    "dblink_exec",
    "dblink_open",
    "dblink_send_query",
    "lo_create",
    "lo_import",
    "lo_export",
    "lo_unlink",
    "load_extension",
];

/// Write words that are also function names (`replace(a, 'x', 'y')`, and
/// `MySQL`'s `insert()` and `truncate()`): harmless when a `(` follows.
const ALSO_FUNCTIONS: &[&str] = &["replace", "truncate", "insert"];

/// `PostgreSQL` settings a `SET` or `RESET` may change while read-only: none
/// of them can make the session write.
const POSTGRES_SETTINGS: &[&str] = &[
    "application_name",
    "client_encoding",
    "client_min_messages",
    "datestyle",
    "extra_float_digits",
    "idle_in_transaction_session_timeout",
    "intervalstyle",
    "lock_timeout",
    "search_path",
    "statement_timeout",
    "timezone",
    "work_mem",
];

/// `MySQL` session variables a `SET` may change while read-only.
const MYSQL_SETTINGS: &[&str] = &[
    "group_concat_max_len",
    "innodb_lock_wait_timeout",
    "lock_wait_timeout",
    "max_execution_time",
    "sql_select_limit",
    "time_zone",
];

/// `SQLite` pragmas that only report when given no value.
const SQLITE_READ_PRAGMAS: &[&str] = &[
    "application_id",
    "auto_vacuum",
    "busy_timeout",
    "cache_size",
    "collation_list",
    "compile_options",
    "data_version",
    "database_list",
    "encoding",
    "foreign_key_check",
    "foreign_keys",
    "freelist_count",
    "function_list",
    "integrity_check",
    "journal_mode",
    "module_list",
    "page_count",
    "page_size",
    "pragma_list",
    "query_only",
    "quick_check",
    "recursive_triggers",
    "schema_version",
    "synchronous",
    "table_list",
    "temp_store",
    "user_version",
];

/// `SQLite` pragmas whose argument names what to report, and sets nothing.
const SQLITE_LOOKUP_PRAGMAS: &[&str] = &[
    "foreign_key_check",
    "foreign_key_list",
    "index_info",
    "index_list",
    "index_xinfo",
    "integrity_check",
    "quick_check",
    "table_info",
    "table_list",
    "table_xinfo",
];

/// Words that may follow `BEGIN` or `START TRANSACTION`, and `SET TRANSACTION`.
/// `WRITE` is not one: a `READ WRITE` transaction switches the guard off.
const TRANSACTION_MODES: &[&str] = &[
    "committed",
    "consistent",
    "deferrable",
    "deferred",
    "exclusive",
    "immediate",
    "isolation",
    "level",
    "not",
    "only",
    "read",
    "repeatable",
    "serializable",
    "snapshot",
    "transaction",
    "uncommitted",
    "with",
    "work",
];

/// `a + b`, or the declared `fallback` when the sum does not fit.
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// `n + 1`, staying at the top of `usize`: no index or depth reaches it.
fn after(n: usize) -> usize {
    add_or(n, 1, usize::MAX)
}

/// One token of a statement: comments and white space are dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A keyword, unquoted identifier or number, lowercased.
    Word(String),
    /// A string or quoted identifier, delimiters included.
    Quoted(String),
    /// Any other character.
    Sym(char),
}

impl Token {
    /// The word, if this is one.
    fn word(&self) -> Option<&str> {
        match self {
            Token::Word(w) => Some(w),
            _ => None,
        }
    }

    /// Whether this is the word `word`.
    fn is(&self, word: &str) -> bool {
        self.word() == Some(word)
    }

    /// Whether this is a word in `words`.
    fn is_one_of(&self, words: &[&str]) -> bool {
        self.word().is_some_and(|w| words.contains(&w))
    }

    /// The name this token calls when a `(` follows: a word, or a quoted
    /// identifier without its delimiters.
    fn name(&self) -> Option<String> {
        match self {
            Token::Word(w) => Some(w.clone()),
            Token::Quoted(q) => {
                let mut chars = q.chars();
                let open = chars.next()?;
                chars.next_back()?;
                matches!(open, '"' | '`' | '[').then(|| chars.as_str().to_lowercase())
            }
            Token::Sym(_) => None,
        }
    }
}

/// The tokens of `chars` as `lexer` reads them. With `dollar_as_code`, a
/// dollar-quoted body is read as SQL (it is usually a function or `DO` body).
fn tokens(sql: &str, lexer: Lexer, dollar_as_code: bool) -> Vec<Token> {
    let chars: Vec<char> = sql.chars().collect();
    let (classes, _) = editor::lex(&chars, lexer);
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = String::new();
    for (c, class) in chars.iter().zip(&classes) {
        let class = match class {
            Class::Dollar if dollar_as_code => Class::Code,
            other => *other,
        };
        let in_word = class == Class::Code && (c.is_alphanumeric() || *c == '_' || !c.is_ascii());
        let in_quoted = matches!(class, Class::Quoted | Class::Dollar);
        if !in_word && !word.is_empty() {
            out.push(Token::Word(std::mem::take(&mut word)));
        }
        if !in_quoted && !quoted.is_empty() {
            out.push(Token::Quoted(std::mem::take(&mut quoted)));
        }
        if in_word {
            word.extend(c.to_lowercase());
        } else if in_quoted {
            quoted.push(*c);
        } else if class == Class::Code && !c.is_whitespace() {
            out.push(Token::Sym(*c));
        }
    }
    if !word.is_empty() {
        out.push(Token::Word(word));
    }
    if !quoted.is_empty() {
        out.push(Token::Quoted(quoted));
    }
    out
}

/// What `sql` may do on a connection of `kind`: [`Access::Write`] unless every
/// reading of the text agrees that it does less.
pub(crate) fn access(sql: &str, kind: Kind) -> Access {
    let mut first = None;
    for lexer in Lexer::all_for(kind) {
        let read = access_with(sql, kind, *lexer);
        if read == Access::Write {
            return Access::Write;
        }
        first.get_or_insert(read);
    }
    first.unwrap_or(Access::Write)
}

/// Whether `sql` needs write mode on a connection of `kind`.
pub(crate) fn writes(sql: &str, kind: Kind) -> bool {
    access(sql, kind) == Access::Write
}

/// [`access`] under one lexer's reading.
fn access_with(sql: &str, kind: Kind, lexer: Lexer) -> Access {
    if editor::has_unclosed_sql(sql, lexer) {
        return Access::Write;
    }
    let all = tokens(sql, lexer, false);
    // One statement only: anything after a `;` would run too.
    let mut pieces = all
        .split(|t| *t == Token::Sym(';'))
        .filter(|p| !p.is_empty());
    let Some(statement) = pieces.next() else {
        return Access::Read; // only comments and white space: nothing runs
    };
    if pieces.next().is_some() || calls_acting_function(statement) {
        return Access::Write;
    }
    statement_access(statement, kind)
}

/// Whether `statement` calls one of [`ACTING_FUNCTIONS`], or holds a
/// `U&"…"` identifier, whose name cannot be read here.
fn calls_acting_function(statement: &[Token]) -> bool {
    let unreadable = statement.windows(3).any(
        |w| matches!(w, [u, Token::Sym('&'), Token::Quoted(q)] if u.is("u") && q.starts_with('"')),
    );
    unreadable
        || statement.windows(2).any(|w| {
            matches!(w, [name, Token::Sym('(')]
                if name.name().is_some_and(|n| ACTING_FUNCTIONS.contains(&n.as_str())))
        })
}

/// [`access`] for the tokens of one statement.
fn statement_access(statement: &[Token], kind: Kind) -> Access {
    let start = statement
        .iter()
        .position(|t| *t != Token::Sym('('))
        .unwrap_or(statement.len());
    let Some((first, rest)) = statement.get(start..).and_then(<[Token]>::split_first) else {
        return Access::Write;
    };
    let Some(first) = first.word() else {
        return Access::Write;
    };
    let server = kind != Kind::Sqlite;
    match first {
        "select" | "values" | "with" => query_access(statement),
        "table" if server => query_access(statement),
        "show" if server => Access::Read,
        "explain" => explain_access(rest, kind),
        "describe" | "desc" if kind == Kind::Mysql => explain_access(rest, kind),
        "pragma" if kind == Kind::Sqlite => pragma_access(rest),
        "set" if server => set_access(rest, kind),
        "reset" if kind == Kind::Postgres => match rest {
            [name] if name.is_one_of(POSTGRES_SETTINGS) => Access::Setting,
            _ => Access::Write,
        },
        "use" if kind == Kind::Mysql && rest.len() == 1 => Access::Setting,
        "begin" => modes_only(rest),
        "start" if server => match rest.split_first() {
            Some((next, modes)) if next.is("transaction") => modes_only(modes),
            _ => Access::Write,
        },
        "commit" | "rollback" => ends_transaction(rest),
        "end" if kind != Kind::Mysql => ends_transaction(rest),
        "abort" if kind == Kind::Postgres => ends_transaction(rest),
        "savepoint" | "release" => Access::Transaction,
        _ => Access::Write,
    }
}

/// A `SELECT`, `VALUES`, `TABLE` or `WITH`: a read unless it holds `INTO` (a
/// new table or a file) or a write word, as a data-modifying `WITH` and
/// `FOR UPDATE` do.
fn query_access(statement: &[Token]) -> Access {
    let write = statement.iter().enumerate().any(|(i, token)| {
        let Some(word) = token.word() else {
            return false;
        };
        let called = statement.get(after(i)) == Some(&Token::Sym('('));
        word == "into"
            || (editor::WRITE_KEYWORDS.contains(&word)
                && !(called && ALSO_FUNCTIONS.contains(&word)))
    });
    if write { Access::Write } else { Access::Read }
}

/// What follows `EXPLAIN` (or `MySQL`'s `DESCRIBE`). A plain one only plans.
/// With `ANALYZE` (or a quoted option, which may spell it) the statement runs,
/// so it must be a read itself. A `PRAGMA` or `SET` takes effect even when
/// only explained, so it is judged as itself.
fn explain_access(rest: &[Token], kind: Kind) -> Access {
    const VERBS: &[&str] = &[
        "select", "with", "values", "table", "insert", "update", "delete", "merge", "replace",
        "create", "execute", "declare", "pragma", "set",
    ];
    let at = rest.iter().position(|t| t.is_one_of(VERBS));
    let (options, statement) = rest.split_at(at.unwrap_or(rest.len()));
    if statement
        .first()
        .is_some_and(|t| t.is_one_of(&["pragma", "set"]))
    {
        return statement_access(statement, kind);
    }
    let runs = rest.iter().any(|t| t.is_one_of(&["analyze", "analyse"]))
        || options.iter().any(|t| matches!(t, Token::Quoted(_)));
    if !runs {
        Access::Read
    } else if statement
        .first()
        .is_some_and(|t| t.is_one_of(&["select", "with", "values", "table"]))
    {
        query_access(statement)
    } else {
        Access::Write
    }
}

/// What follows `PRAGMA`: `[schema.]name`, then nothing, or `(argument)` for a
/// lookup pragma. An assignment, and any other pragma, is a write.
fn pragma_access(rest: &[Token]) -> Access {
    let rest = match rest {
        [_, Token::Sym('.'), unqualified @ ..] => unqualified,
        _ => rest,
    };
    let read = match rest {
        [name] => name.is_one_of(SQLITE_READ_PRAGMAS),
        [name, Token::Sym('('), _, Token::Sym(')')] => name.is_one_of(SQLITE_LOOKUP_PRAGMAS),
        _ => false,
    };
    if read { Access::Read } else { Access::Write }
}

/// `BEGIN` / `START TRANSACTION` and their modes: transaction control, unless
/// a mode asks for more (`READ WRITE`).
fn modes_only(modes: &[Token]) -> Access {
    let safe = modes
        .iter()
        .all(|t| *t == Token::Sym(',') || t.is_one_of(TRANSACTION_MODES));
    if safe {
        Access::Transaction
    } else {
        Access::Write
    }
}

/// `COMMIT`, `ROLLBACK` and their spellings. `… PREPARED 'id'` ends a
/// two-phase transaction left by someone else, which writes.
fn ends_transaction(rest: &[Token]) -> Access {
    if rest.iter().any(|t| t.is("prepared")) {
        Access::Write
    } else {
        Access::Transaction
    }
}

/// What follows `SET` on a server engine: a setting only when every part of it
/// is on the engine's safe list.
fn set_access(rest: &[Token], kind: Kind) -> Access {
    let safe = if kind == Kind::Postgres {
        postgres_set(rest)
    } else {
        !rest.is_empty() && rest.split(|t| *t == Token::Sym(',')).all(mysql_assignment)
            || mysql_set_statement(rest)
    };
    if safe { Access::Setting } else { Access::Write }
}

/// Whether `value` is made of literals and names only: no call, no subquery.
fn plain_value(value: &[Token]) -> bool {
    !value.is_empty() && !value.contains(&Token::Sym('('))
}

/// Whether `PostgreSQL`'s `SET rest` changes only safe settings.
fn postgres_set(rest: &[Token]) -> bool {
    let rest = match rest.split_first() {
        Some((scope, tail)) if scope.is_one_of(&["session", "local"]) => tail,
        _ => rest,
    };
    match rest {
        [a, b, c, modes @ ..] if a.is("characteristics") && b.is("as") && c.is("transaction") => {
            modes_only(modes) == Access::Transaction
        }
        [a, modes @ ..] if a.is("transaction") => modes_only(modes) == Access::Transaction,
        [a, b, value @ ..] if a.is("time") && b.is("zone") => plain_value(value),
        [a, value @ ..] if a.is("names") => plain_value(value),
        [name, op, value @ ..] if name.is_one_of(POSTGRES_SETTINGS) => {
            (*op == Token::Sym('=') || op.is("to")) && plain_value(value)
        }
        _ => false,
    }
}

/// Whether `MySQL`'s `SET rest` is `NAMES`, `CHARACTER SET` or a session's
/// transaction characteristics.
fn mysql_set_statement(rest: &[Token]) -> bool {
    let rest = match rest.split_first() {
        Some((scope, tail)) if scope.is("session") => tail,
        _ => rest,
    };
    match rest {
        [a, modes @ ..] if a.is("transaction") => modes_only(modes) == Access::Transaction,
        [a, value @ ..] if a.is("names") => plain_value(value),
        [a, b, value @ ..] if a.is("character") && b.is("set") => plain_value(value),
        _ => false,
    }
}

/// Whether one `MySQL` assignment sets a user variable or a safe session
/// variable to a literal.
fn mysql_assignment(part: &[Token]) -> bool {
    if part
        .iter()
        .any(|t| t.is_one_of(&["global", "persist", "persist_only", "password"]))
    {
        return false;
    }
    let (user_variable, part) = match part {
        [
            Token::Sym('@'),
            Token::Sym('@'),
            scope,
            Token::Sym('.'),
            tail @ ..,
        ] if scope.is_one_of(&["session", "local"]) => (false, tail),
        [Token::Sym('@'), Token::Sym('@'), tail @ ..] => (false, tail),
        [Token::Sym('@'), tail @ ..] => (true, tail),
        [scope, tail @ ..] if scope.is_one_of(&["session", "local"]) => (false, tail),
        _ => (false, part),
    };
    let Some((name, tail)) = part.split_first() else {
        return false;
    };
    let ([Token::Sym('='), value @ ..] | [Token::Sym(':'), Token::Sym('='), value @ ..]) = tail
    else {
        return false;
    };
    (user_variable || name.is_one_of(MYSQL_SETTINGS)) && plain_value(value)
}

/// Whether `sql` holds an `UPDATE` or `DELETE` with no `WHERE` of its own, under
/// any of the readings in `lexers`, dollar-quoted bodies included: it changes
/// every row, so it always asks (T1170).
pub(crate) fn changes_every_row(sql: &str, lexers: &[Lexer]) -> bool {
    lexers.iter().any(|lexer| {
        let all = tokens(sql, *lexer, true);
        all.iter().enumerate().any(|(i, token)| {
            let (needs, after) = match token.word() {
                Some("delete") => ("from", all.get(after(i)..)),
                // `DO UPDATE SET` and `THEN UPDATE SET` are clauses of an
                // INSERT or MERGE, and `ON UPDATE SET NULL` of a foreign key.
                Some("update") => (
                    "set",
                    all.get(after(i)..)
                        .filter(|rest| !rest.first().is_some_and(|t| t.is("set"))),
                ),
                _ => return false,
            };
            after.is_some_and(|rest| lacks_where(rest, needs))
        })
    })
}

/// Whether the rest of a statement holds `needs` (`FROM` of a `DELETE`, `SET` of
/// an `UPDATE`) and no `WHERE`, both at the statement's own parenthesis depth.
fn lacks_where(rest: &[Token], needs: &str) -> bool {
    let mut depth = 0usize;
    let mut found = false;
    for token in rest {
        match token {
            Token::Sym('(') => depth = after(depth),
            Token::Sym(')') => match depth.checked_sub(1) {
                Some(up) => depth = up,
                None => break,
            },
            Token::Sym(';') if depth == 0 => break,
            Token::Word(w) if depth == 0 => {
                if w == "where" && found {
                    return false;
                }
                found |= w == needs;
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod behavior_tests {
    use super::{Access, access, changes_every_row};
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
}
