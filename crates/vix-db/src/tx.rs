//! What a statement that ran does to the session's transaction (T1165).
//!
//! No driver offers the server's transaction status to its caller (`sqlx`
//! keeps `PostgreSQL`'s and `MySQL`'s flag to itself, and `SQLite`'s needs
//! `unsafe`), so it is read from the statement, past its comments, per engine.
//! Where the statement cannot say — a procedure call, a statement this reader
//! does not know, an error that may or may not have rolled the transaction
//! back — the state is **unknown**: a write then asks, staged changes are not
//! applied, and `COMMIT` or `ROLLBACK` settles it.

use super::TxState;
use super::connect::Kind;
use super::editor::{self, Lexer};
use super::guard;

/// The client's view of the session's transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct State {
    /// Whether a transaction is open, or open and failed.
    pub(crate) tx: TxState,
    /// Whether `tx` may be wrong.
    pub(crate) unknown: bool,
    /// `MySQL` `autocommit = 0`: the next statement that touches data opens a
    /// transaction by itself.
    pub(crate) autocommit_off: bool,
}

/// What one statement does to the transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    /// Nothing, whatever the session's settings.
    Same,
    /// Reads or writes data: nothing, unless autocommit is off.
    Data,
    /// A transaction is open afterwards.
    Opens,
    /// No transaction is open afterwards.
    Closes,
    /// `ROLLBACK TO`: a failed transaction is usable again.
    Recovers,
    /// `RELEASE` on `SQLite`, which commits when it releases the savepoint
    /// that opened the transaction.
    Releases,
    /// `SET autocommit = 0`.
    AutocommitOff,
    /// `SET autocommit = 1`: commits when it was off.
    AutocommitOn,
    /// Cannot be told from the text.
    Unknown,
    /// A `PostgreSQL` `COMMIT` or `ROLLBACK` with something this reader does not
    /// expect after it: a typing mistake, which leaves the transaction failed.
    Mistyped,
}

/// The state after `sql` ran on a `kind` session that was in `before`, having
/// succeeded (`ok`) or failed. Where the server's settings change how the text
/// reads and the readings disagree, the state is unknown.
pub(crate) fn after(before: State, sql: &str, kind: Kind, ok: bool) -> State {
    let mut readings = Lexer::all_for(kind)
        .iter()
        .map(|&lexer| read(before, sql, kind, lexer, ok));
    let first = readings.next().unwrap_or(before);
    let mut out = first;
    // A statement whose text cannot be trusted may have done anything.
    if kind == Kind::Mysql && editor::mysql_reading_unsure(sql) {
        out.unknown = true;
        if out.tx == TxState::None {
            out.tx = before.tx;
        }
    }
    for other in readings {
        if other != first {
            out.unknown = true;
            if out.tx == TxState::None {
                out.tx = other.tx;
            }
        }
    }
    out
}

/// [`after`] under one way of lexing the text.
fn read(before: State, sql: &str, kind: Kind, lexer: Lexer, ok: bool) -> State {
    let chars: Vec<char> = sql.chars().collect();
    let effects: Vec<Effect> = editor::statement_spans_with(sql, lexer)
        .into_iter()
        .filter_map(|(from, to)| chars.get(from..to))
        .map(|piece| piece.iter().collect::<String>())
        .map(|piece| (editor::code_words(&piece, lexer), piece))
        .filter(|(words, _)| !words.is_empty())
        .map(|(words, piece)| match effect(&words, kind) {
            Effect::Closes | Effect::Opens
                if kind == Kind::Postgres && !well_formed_end(&piece, lexer) =>
            {
                Effect::Mistyped
            }
            other => other,
        })
        .collect();
    if ok {
        return effects.into_iter().fold(before, succeeded);
    }
    match effects.as_slice() {
        [] => before,
        [one] => failed(before, *one, kind),
        // Which of several statements ran is not known.
        _ => State {
            unknown: true,
            ..before
        },
    }
}

/// The state after a statement of this `effect` succeeded.
fn succeeded(mut state: State, effect: Effect) -> State {
    match effect {
        Effect::Same => {}
        Effect::Data => {
            if state.autocommit_off && state.tx == TxState::None {
                state.tx = TxState::Open;
            }
        }
        Effect::Opens => {
            state.tx = TxState::Open;
            state.unknown = false;
        }
        Effect::Closes => {
            state.tx = TxState::None;
            state.unknown = false;
        }
        Effect::Recovers => {
            if state.tx == TxState::Aborted {
                state.tx = TxState::Open;
            }
        }
        Effect::Releases => state.unknown |= state.tx != TxState::None,
        Effect::AutocommitOff => state.autocommit_off = true,
        Effect::AutocommitOn => {
            if state.autocommit_off {
                state = State::default();
            }
        }
        Effect::Unknown | Effect::Mistyped => state.unknown = true,
    }
    state
}

/// The state after a statement of this `effect` failed. Only `PostgreSQL`
/// fails the whole transaction with the statement; the others may keep it, or
/// have rolled it back or committed it.
fn failed(mut state: State, effect: Effect, kind: Kind) -> State {
    let open = state.tx != TxState::None;
    match (kind, effect) {
        // A failed `COMMIT` on PostgreSQL rolls back.
        (Kind::Postgres, Effect::Closes) => {
            state.tx = TxState::None;
            state.unknown = false;
        }
        (Kind::Postgres, _) => {
            if open {
                state.tx = TxState::Aborted;
                state.unknown |= effect == Effect::Mistyped;
            }
        }
        (_, Effect::Unknown) => state.unknown = true,
        _ => state.unknown |= open,
    }
    state
}

/// Whether `piece`, a `PostgreSQL` statement that begins or ends a transaction,
/// is one the server parses: `COMMIT`, `END`, `ABORT` or `ROLLBACK` with
/// `[WORK | TRANSACTION] [AND [NO] CHAIN]`. Any other statement is not judged
/// here.
fn well_formed_end(piece: &str, lexer: Lexer) -> bool {
    let first = editor::first_word(piece, lexer).unwrap_or_default();
    if !["commit", "end", "abort", "rollback"].contains(&first.as_str()) {
        return true;
    }
    let Some(words) = guard::bare_words(piece, lexer) else {
        return false;
    };
    let mut rest: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
    if matches!(rest.first(), Some(&("work" | "transaction"))) {
        rest.remove(0);
    }
    matches!(
        rest.as_slice(),
        [] | ["and", "chain"] | ["and", "no", "chain"]
    )
}

/// What `SQLite`'s refusal of a transaction command says about the session:
/// the one answer a driver gives here.
pub(crate) fn refusal(mut state: State, error: &str) -> State {
    if error.contains("cannot start a transaction within a transaction") {
        state.tx = TxState::Open;
        state.unknown = false;
    } else if error.contains("no transaction is active") {
        state.tx = TxState::None;
        state.unknown = false;
    }
    state
}

/// Whether running `sql` executes a statement it also explains
/// ([`guard::explain_runs`]), so that it must be rolled back.
pub(crate) fn explain_executes(sql: &str, kind: Kind) -> bool {
    guard::explain_runs(sql, kind)
}

/// Whether `sql` is more than one statement under any way `kind` may read it.
pub(crate) fn several_statements(sql: &str, kind: Kind) -> bool {
    let chars: Vec<char> = sql.chars().collect();
    Lexer::all_for(kind).iter().any(|&lexer| {
        editor::statement_spans_with(sql, lexer)
            .into_iter()
            .filter_map(|(from, to)| chars.get(from..to))
            .map(|piece| piece.iter().collect::<String>())
            .filter(|piece| editor::first_word(piece, lexer).is_some())
            .nth(1)
            .is_some()
    })
}

/// The effect of the statement whose words are `words`.
fn effect(words: &[String], kind: Kind) -> Effect {
    match kind {
        Kind::Postgres => postgres(words),
        Kind::Mysql => mysql(words),
        Kind::Sqlite => sqlite(words),
    }
}

/// Whether `words` holds `word`.
fn has(words: &[String], word: &str) -> bool {
    words.iter().any(|w| w == word)
}

/// The word at `i`, or nothing.
fn word(words: &[String], i: usize) -> &str {
    words.get(i).map_or("", String::as_str)
}

/// `COMMIT`, `ROLLBACK` and their synonyms, with `AND [NO] CHAIN`.
fn end_of_transaction(words: &[String]) -> Effect {
    if has(words, "chain") && !has(words, "no") {
        Effect::Opens
    } else {
        Effect::Closes
    }
}

/// `PostgreSQL`.
fn postgres(words: &[String]) -> Effect {
    match word(words, 0) {
        "begin" => Effect::Opens,
        "start" if word(words, 1) == "transaction" => Effect::Opens,
        "commit" | "end" | "abort" | "rollback" if has(words, "prepared") => Effect::Same,
        "rollback" if has(words, "to") => Effect::Recovers,
        "commit" | "end" | "abort" | "rollback" => end_of_transaction(words),
        "prepare" if word(words, 1) == "transaction" => Effect::Closes,
        // A procedure cannot end the caller's transaction block.
        "select" | "insert" | "update" | "delete" | "merge" | "with" | "values" | "table"
        | "explain" | "analyze" | "analyse" | "vacuum" | "copy" | "declare" | "fetch" | "move"
        | "close" | "do" | "call" | "execute" | "create" | "alter" | "drop" | "truncate"
        | "grant" | "revoke" | "comment" | "reindex" | "cluster" | "refresh" | "lock"
        | "import" | "reassign" | "security" => Effect::Data,
        "set" | "reset" | "show" | "savepoint" | "release" | "prepare" | "deallocate"
        | "listen" | "unlisten" | "notify" | "discard" | "load" | "checkpoint" => Effect::Same,
        _ => Effect::Unknown,
    }
}

/// `SQLite`.
fn sqlite(words: &[String]) -> Effect {
    match word(words, 0) {
        // A savepoint outside a transaction opens one.
        "begin" | "savepoint" => Effect::Opens,
        "rollback" if has(words, "to") => Effect::Recovers,
        "commit" | "end" | "rollback" => Effect::Closes,
        "release" => Effect::Releases,
        "select" | "insert" | "update" | "delete" | "replace" | "with" | "values" | "create"
        | "drop" | "alter" | "vacuum" | "analyze" | "reindex" => Effect::Data,
        "explain" | "pragma" | "attach" | "detach" => Effect::Same,
        _ => Effect::Unknown,
    }
}

/// `MySQL` and `MariaDB`, whose data-definition, account, maintenance and
/// replication statements commit by themselves.
fn mysql(words: &[String]) -> Effect {
    let temporary = words.iter().take(4).any(|w| w == "temporary");
    match word(words, 0) {
        // `BEGIN NOT ATOMIC` is a MariaDB compound statement.
        "begin" if word(words, 1) == "not" => Effect::Unknown,
        "begin" => Effect::Opens,
        "start" => match word(words, 1) {
            "transaction" => Effect::Opens,
            "replica" | "slave" | "group_replication" => Effect::Closes,
            _ => Effect::Unknown,
        },
        "rollback" if has(words, "to") => Effect::Recovers,
        "commit" | "rollback" => end_of_transaction(words),
        "create" | "drop" if temporary => Effect::Data,
        "create" | "drop" | "alter" | "rename" | "truncate" | "grant" | "revoke" | "lock"
        | "check" | "optimize" | "repair" | "cache" | "flush" | "reset" | "install"
        | "uninstall" | "change" | "stop" => Effect::Closes,
        "analyze" if has(words, "table") => Effect::Closes,
        "load" if word(words, 1) == "index" => Effect::Closes,
        "set" => mysql_set(words),
        "select" | "insert" | "update" | "delete" | "replace" | "with" | "values" | "table"
        | "analyze" | "load" | "do" | "handler" => Effect::Data,
        "explain" | "describe" | "desc" | "show" | "use" | "savepoint" | "release" | "prepare"
        | "deallocate" | "kill" | "end" => Effect::Same,
        "unlock" => Effect::Releases,
        _ => Effect::Unknown,
    }
}

/// `MySQL`'s `SET`: only `autocommit` and `password` touch the transaction.
fn mysql_set(words: &[String]) -> Effect {
    if word(words, 1) == "password" {
        return Effect::Closes;
    }
    let mut rest = words.iter().skip_while(|w| *w != "autocommit");
    if rest.next().is_none() {
        return Effect::Same;
    }
    match rest.next().map(String::as_str) {
        Some("0" | "off" | "false") => Effect::AutocommitOff,
        Some("1" | "on" | "true") => Effect::AutocommitOn,
        _ => Effect::Unknown,
    }
}
