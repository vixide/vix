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
//! boundary for that. A reading the server would reject outright does not count
//! ([`editor::rejected_outright`]), and `MySQL` text that no one reading can be
//! trusted for is a write ([`editor::mysql_reading_unsure`]).
//! Owning spec: `crates/vix-db/spec/index.md`.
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
    "lo_create",
    "lo_import",
    "lo_export",
    "lo_unlink",
    "lo_from_bytea",
    "lo_put",
    "lo_open",
    "lo_truncate",
    "lo_truncate64",
    "lowrite",
    "load_extension",
    // These run SQL handed to them in a string.
    "ts_stat",
    "ts_rewrite",
    "connectby",
    "xpath_table",
    // These act on the server.
    "pg_promote",
    "pg_drop_replication_slot",
    "pg_create_physical_replication_slot",
    "pg_create_logical_replication_slot",
    "pg_copy_physical_replication_slot",
    "pg_copy_logical_replication_slot",
    "pg_sync_replication_slots",
    "pg_start_backup",
    "pg_stop_backup",
    "pg_switch_wal",
    "pg_switch_xlog",
    "pg_create_restore_point",
    "pg_rotate_logfile_old",
    "pg_log_backend_memory_contexts",
    "pg_log_standby_snapshot",
    "pg_import_system_collations",
    "pg_notify",
    "pg_stat_statements_reset",
    "pg_stat_force_next_flush",
    "pg_extension_config_dump",
    "pg_truncate_visibility_map",
    "brin_summarize_new_values",
    "brin_summarize_range",
    "brin_desummarize_range",
    "gin_clean_pending_list",
    "get_lock",
    "release_lock",
    "release_all_locks",
    "sys_exec",
    "sys_eval",
    "writefile",
    "fts3_tokenizer",
];

/// Families of [`ACTING_FUNCTIONS`]: every function whose name starts so.
const ACTING_PREFIXES: &[&str] = &[
    "query_to_xml",
    "cursor_to_xml",
    "crosstab",
    "dblink",
    "pg_advisory_",
    "pg_try_advisory_",
    "pg_replication_",
    "pg_logical_",
    "pg_backup_",
    "pg_wal_replay_",
    "pg_xlog_replay_",
    "pg_stat_reset",
    "pg_file_",
    "binary_upgrade_",
    "group_replication_",
    "asynchronous_connection_failover_",
    "keyring_key_",
    "audit_log_",
    "version_tokens_",
];

/// Character sets in which no byte of a longer character is a quote or a
/// backslash. Under any other (`gbk`, `sjis`, `big5`, …) the server could read
/// the `UTF-8` text sent to it otherwise than it was judged.
const SAFE_CHARSETS: &[&str] = &["utf8", "utf8mb3", "utf8mb4", "utf-8", "unicode"];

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

/// The words of one statement, when it holds nothing else but comments, white
/// space and `;`.
pub(crate) fn bare_words(sql: &str, lexer: Lexer) -> Option<Vec<String>> {
    tokens(sql, lexer, false)
        .into_iter()
        .filter(|t| *t != Token::Sym(';'))
        .map(|t| match t {
            Token::Word(w) => Some(w),
            Token::Quoted(_) | Token::Sym(_) => None,
        })
        .collect()
}

/// What `sql` may do on a connection of `kind`: [`Access::Write`] unless every
/// reading of the text that a server would not reject outright
/// ([`editor::rejected_outright`]) agrees that it does less.
pub(crate) fn access(sql: &str, kind: Kind) -> Access {
    if kind == Kind::Mysql && editor::mysql_reading_unsure(sql) {
        return Access::Write;
    }
    let mut first = None;
    for lexer in Lexer::all_for(kind) {
        if editor::rejected_outright(sql, *lexer) {
            continue;
        }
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
            if name.name().is_some_and(|n| {
                ACTING_FUNCTIONS.contains(&n.as_str())
                    || ACTING_PREFIXES.iter().any(|prefix| n.starts_with(prefix))
            }))
        })
}

/// What may follow `EXPLAIN` to be explained, and so ends its options.
const EXPLAINED_VERBS: &[&str] = &[
    "select", "with", "values", "table", "insert", "update", "delete", "merge", "replace",
    "create", "execute", "declare", "pragma", "set",
];

/// Whether running `sql` executes a statement it also explains, by what any
/// reading of it does: `EXPLAIN ANALYZE` (`ANALYSE`, or a quoted `PostgreSQL`
/// option, which may spell it), `MySQL`'s `DESCRIBE`/`DESC ANALYZE` and
/// `MariaDB`'s `ANALYZE <statement>`. `SQLite`'s `EXPLAIN` runs nothing.
pub(crate) fn explain_runs(sql: &str, kind: Kind) -> bool {
    if kind == Kind::Sqlite {
        return false;
    }
    // Where no reading can be trusted, the word anywhere is enough.
    if kind == Kind::Mysql
        && editor::mysql_reading_unsure(sql)
        && sql
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .any(|w| w.eq_ignore_ascii_case("analyze") || w.eq_ignore_ascii_case("analyse"))
    {
        return true;
    }
    Lexer::all_for(kind).iter().any(|&lexer| {
        tokens(sql, lexer, false)
            .split(|t| *t == Token::Sym(';'))
            .any(|statement| statement_explain_runs(statement, kind))
    })
}

/// [`explain_runs`] for the tokens of one statement of a server engine.
fn statement_explain_runs(statement: &[Token], kind: Kind) -> bool {
    let mut rest = statement.iter().skip_while(|t| **t == Token::Sym('('));
    let Some(first) = rest.next().and_then(Token::word) else {
        return false;
    };
    let rest: Vec<&Token> = rest.collect();
    let analyzes = rest.iter().any(|t| t.is_one_of(&["analyze", "analyse"]));
    match first {
        "explain" => {
            analyzes
                || (kind == Kind::Postgres
                    && rest
                        .iter()
                        .take_while(|t| !t.is_one_of(EXPLAINED_VERBS))
                        .any(|t| matches!(t, Token::Quoted(_))))
        }
        "describe" | "desc" => kind == Kind::Mysql && analyzes,
        // `ANALYZE [LOCAL] TABLE` gathers statistics and explains nothing.
        "analyze" => {
            kind == Kind::Mysql
                && !rest
                    .first()
                    .is_some_and(|t| t.is_one_of(&["table", "local", "no_write_to_binlog"]))
        }
        _ => false,
    }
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
    let at = rest.iter().position(|t| t.is_one_of(EXPLAINED_VERBS));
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
        [a, value @ ..] if a.is("names") => safe_charset(value),
        [name, op, value @ ..] if name.is_one_of(POSTGRES_SETTINGS) => {
            (*op == Token::Sym('=') || op.is("to"))
                && if name.is("client_encoding") {
                    safe_charset(value)
                } else {
                    plain_value(value)
                }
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
        [a, value @ ..] if a.is("names") => safe_charset(value),
        [a, b, value @ ..] if a.is("character") && b.is("set") => safe_charset(value),
        _ => false,
    }
}

/// Whether `value` names one of [`SAFE_CHARSETS`], with an optional `COLLATE`,
/// and nothing after: a `, variable = value` could follow otherwise.
fn safe_charset(value: &[Token]) -> bool {
    let name = match value {
        [name] => name,
        [name, collate, Token::Word(_) | Token::Quoted(_)] if collate.is("collate") => name,
        _ => return false,
    };
    let name = match name {
        Token::Word(w) => w.clone(),
        Token::Quoted(q) => q.trim_matches(['\'', '"']).to_ascii_lowercase(),
        Token::Sym(_) => return false,
    };
    SAFE_CHARSETS.contains(&name.as_str())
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
            // SQLite reads nothing after a NUL, a `WHERE` included.
            Token::Sym('\0') => break,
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
mod behavior_tests;
