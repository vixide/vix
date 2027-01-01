//! The confirmation before a statement changes something (T781, T1170): when
//! to ask, why it asks, and its keys. Cancel is the default answer; only `y`
//! runs. Owning spec: `crates/vix-db/spec/index.md`.

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::compare::review::Screen;
use super::editor::Lexer;
use super::execute::PendingRun;
use super::{Browser, Outcome, TxState, View, connect, editor, guard, tx};

/// Lines `PageUp` and `PageDown` scroll the statements by.
const PAGE: usize = 10;

/// `a + b`, or the declared `fallback` when the sum does not fit: a scroll
/// position past the top of `usize` stays at the top.
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// `a - b`, or the declared `fallback` (the first line) below zero.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

impl Browser {
    /// Whether `sql` needs write mode on the active connection
    /// ([`guard::writes`]); with none, under any engine.
    pub(super) fn writes(&self, sql: &str) -> bool {
        match self.conn.as_ref() {
            Some(conn) => guard::writes(sql, conn.kind),
            None => [
                connect::Kind::Sqlite,
                connect::Kind::Postgres,
                connect::Kind::Mysql,
            ]
            .into_iter()
            .any(|kind| guard::writes(sql, kind)),
        }
    }

    /// Whether running `sql` must first show it and ask: the engine-aware form
    /// of [`editor::needs_confirmation`].
    pub(super) fn asks(&self, sql: &str) -> bool {
        self.writes(sql)
            && (self.unreadable(sql)
                || editor::always_asks(
                    sql,
                    self.lexers(),
                    self.active_environment(),
                    // An uncertain transaction counts as none: the write asks.
                    self.tx != TxState::None && !self.tx_unknown(),
                ))
    }

    /// Whether what the server runs of `sql` cannot be told from its text
    /// ([`editor::mysql_reading_unsure`]), so a check for what it holds could
    /// miss it.
    fn unreadable(&self, sql: &str) -> bool {
        self.conn
            .as_ref()
            .is_some_and(|c| c.kind == connect::Kind::Mysql)
            && editor::mysql_reading_unsure(sql)
    }

    /// The readings of the active connection's engine (every engine's with
    /// none).
    fn lexers(&self) -> &'static [Lexer] {
        match self.conn.as_ref() {
            Some(conn) => Lexer::all_for(conn.kind),
            None => &Lexer::ALL,
        }
    }

    /// Hold `run` and show the confirmation view, from its top.
    pub(super) fn ask(&mut self, run: PendingRun) {
        self.pending_run = Some(run);
        self.view_scroll = 0;
        self.view = View::Confirm;
    }

    /// Why the pending execution asks, one translated line each; empty when
    /// nothing is pending (T1170).
    #[must_use]
    pub fn pending_reasons(&self) -> Vec<String> {
        let statements = self.pending_statements();
        let written: Vec<&String> = statements.iter().filter(|s| self.writes(s)).collect();
        let mut why = Vec::new();
        if statements.is_empty() {
            return why;
        }
        if written.iter().any(|s| editor::is_destructive_statement(s)) {
            why.push(t!("ui.db_confirm_why_destructive").to_string());
        }
        if written
            .iter()
            .any(|s| guard::changes_every_row(s, self.lexers()))
        {
            why.push(t!("ui.db_confirm_why_every_row").to_string());
        }
        if written.iter().any(|s| !editor::is_write_statement(s)) {
            why.push(t!("ui.db_confirm_why_unrecognized").to_string());
        }
        if matches!(self.pending_run, Some(PendingRun::Explain(..)))
            || written
                .iter()
                .any(|s| tx::explain_executes(s, self.engine()))
        {
            why.push(t!("ui.db_confirm_why_explain").to_string());
        }
        if self.active_environment().is_production() {
            why.push(t!("ui.db_confirm_why_production").to_string());
        }
        if self.tx == TxState::None {
            why.push(t!("ui.db_confirm_why_no_transaction").to_string());
        }
        if why.is_empty() {
            // Execute All asks for any write, inside a transaction too.
            why.push(t!("ui.db_confirm_why_script").to_string());
        }
        why
    }

    /// Whether a confirmation (the workbench's or the schema compare's) is on
    /// screen.
    pub(super) fn confirming(&self) -> bool {
        self.view == View::Confirm
            || self
                .compare
                .as_ref()
                .is_some_and(|c| c.screen == Screen::Confirm)
    }

    /// Keys on the confirmation: `y` runs the pending execution; `Enter`, Esc,
    /// `n` or `q` discards it (Cancel has the focus, T1170); the arrows and
    /// page keys scroll the statements.
    pub(super) fn key_confirm(&mut self, key: KeyEvent) -> Outcome {
        let chord = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('y' | 'Y') if !chord => {
                self.view = View::Workbench;
                self.view_scroll = 0;
                self.run_pending();
            }
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char('n' | 'q') => {
                self.pending_run = None;
                // Cancelling a confirmed (possibly parameterized) write discards
                // any staged history template so it can't attach to a later query.
                self.history_override = None;
                self.view_scroll = 0;
                self.view = View::Workbench;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.view_scroll = sub_or(self.view_scroll, 1, 0);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.view_scroll = add_or(self.view_scroll, 1, usize::MAX);
            }
            KeyCode::PageUp => {
                self.view_scroll = sub_or(self.view_scroll, PAGE, 0);
            }
            KeyCode::PageDown => {
                self.view_scroll = add_or(self.view_scroll, PAGE, usize::MAX);
            }
            KeyCode::Home => self.view_scroll = 0,
            _ => {}
        }
        Outcome::Consumed
    }
}
