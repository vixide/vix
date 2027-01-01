//! Asking before something would be lost: staged grid changes (T1163), or a
//! transaction that is open, or may be (T1165).
//!
//! The question is a modal layer over whatever view is showing. The action that
//! raised it is held, and runs once the answer allows it.

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::{Browser, Outcome, TxState, View, catalog};

/// What the workbench is asking before it goes on (see [`Browser::question`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Question {
    /// Staged changes would be lost: `y` discards them and goes on; `n`, `Esc`
    /// and `Enter` stay.
    DiscardStaged,
    /// The connection is about to be left with a transaction open: `c`
    /// commits, `r` rolls back, and `s`, `Esc` and `Enter` stay.
    OpenTransaction {
        /// Whether `c` is offered: a failed transaction, and one a statement
        /// is still running in, can only be rolled back.
        can_commit: bool,
        /// Whether a transaction only may be open.
        unknown: bool,
    },
}

/// The action waiting for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    Execute,
    ExecuteAll,
    Explain(bool),
    Preview,
    Detail(catalog::Detail),
    Relations,
    FollowFk,
    Import,
    Connect(usize),
    /// A connection that is ready and waiting to replace this one.
    Connected,
    Disconnect,
    Close,
}

impl Browser {
    /// The question waiting for an answer, which the host draws over the
    /// overlay; every key goes to it until it is answered.
    #[must_use]
    pub fn question(&self) -> Option<Question> {
        self.held.map(|(question, _)| question)
    }

    /// Whether the overlay may be closed now. `false` opens the question about
    /// what would be lost; answering it closes ([`Outcome::Close`]) or stays.
    /// For a host that quits without a key the overlay sees.
    pub fn request_close(&mut self) -> bool {
        !self.hold_to_leave(Held::Close)
    }

    /// [`Browser::disconnect`], asking first about what would be lost.
    pub fn request_disconnect(&mut self) {
        if !self.hold_to_leave(Held::Disconnect) {
            self.disconnect();
        }
    }

    /// Whether `next` must wait because staged changes would be lost; opens the
    /// question.
    pub(crate) fn hold_for_staged(&mut self, next: Held) -> bool {
        let staged = self.has_staged_changes();
        if staged {
            self.held = Some((Question::DiscardStaged, next));
        }
        staged
    }

    /// Whether `next`, which leaves the connection, must wait: first for staged
    /// changes, then for the transaction.
    pub(crate) fn hold_to_leave(&mut self, next: Held) -> bool {
        if self.hold_for_staged(next) {
            return true;
        }
        let unknown = self.tx_unknown();
        // Without a session there is nothing to lose.
        if self.session.is_none() || (self.tx == TxState::None && !unknown) {
            return false;
        }
        let can_commit = self.tx != TxState::Aborted && !self.query_running();
        let question = Question::OpenTransaction {
            can_commit,
            unknown,
        };
        self.held = Some((question, next));
        true
    }

    /// Forget every staged change, new rows included. The grid stays the
    /// preview it was.
    fn drop_staged(&mut self) {
        let inserted: Vec<usize> = (0..self.grid.rows.len())
            .rev()
            .filter(|&row| self.staged.is_inserted(row))
            .collect();
        for row in inserted {
            self.discard_new_row(row);
        }
        self.edits.clear();
        self.staged.clear();
        self.message = None;
    }

    /// Keys while a question is open.
    pub(super) fn key_question(&mut self, key: KeyEvent) -> Outcome {
        let Some((question, next)) = self.held else {
            return Outcome::Consumed;
        };
        let stay = matches!(key.code, KeyCode::Esc | KeyCode::Enter);
        if key.modifiers.contains(KeyModifiers::CONTROL) && !stay {
            return Outcome::Consumed;
        }
        match (question, key.code) {
            (Question::DiscardStaged, KeyCode::Char('y')) => {
                self.held = None;
                self.drop_staged();
                return self.resume(next);
            }
            (Question::OpenTransaction { can_commit, .. }, KeyCode::Char('c')) if can_commit => {
                self.held = None;
                return self.end_and_resume("COMMIT", "msg.db_tx_commit", next);
            }
            (Question::OpenTransaction { .. }, KeyCode::Char('r')) => {
                self.held = None;
                return self.end_and_resume("ROLLBACK", "msg.db_tx_rollback", next);
            }
            (Question::DiscardStaged, KeyCode::Char('n' | 'q'))
            | (Question::OpenTransaction { .. }, KeyCode::Char('s' | 'q')) => self.stay(next),
            _ if stay => self.stay(next),
            _ => {}
        }
        Outcome::Consumed
    }

    /// Drop the question and what it held.
    fn stay(&mut self, next: Held) {
        self.held = None;
        // A ready connection would only ask again.
        if next == Held::Connected {
            self.pending_connect = None;
            self.message = None;
        }
    }

    /// End the transaction with `sql` and go on; a command that fails stays,
    /// with its error on the status line.
    fn end_and_resume(&mut self, sql: &str, message: &str, next: Held) -> Outcome {
        if self.query_running() {
            // The session is mid-statement: dropping it rolls back.
            self.cancel_by_reconnect();
        } else {
            self.run_tx(sql, message);
        }
        if self.tx != TxState::None || self.tx_unknown() {
            return Outcome::Consumed;
        }
        self.resume(next)
    }

    /// Run the held action. It asks again if something else would be lost.
    fn resume(&mut self, next: Held) -> Outcome {
        match next {
            Held::Execute => self.execute(),
            Held::ExecuteAll => self.execute_all(),
            Held::Explain(analyze) => self.explain(analyze),
            Held::Preview => self.preview_selected(),
            Held::Detail(detail) => self.show_detail(detail),
            Held::Relations => self.show_relations(),
            Held::FollowFk => self.follow_fk(),
            Held::Import => self.do_import(),
            Held::Connect(idx) => {
                self.view = View::Connections;
                self.start_connect(idx);
            }
            // `poll_connect` takes it from here.
            Held::Connected => {}
            Held::Disconnect => self.request_disconnect(),
            Held::Close => {
                if self.request_close() {
                    return Outcome::Close;
                }
            }
        }
        Outcome::Consumed
    }
}
