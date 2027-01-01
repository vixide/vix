//! `EXPLAIN ANALYZE` executes the statement it explains, so the workbench runs
//! it inside a transaction — or, in the user's own, under a savepoint — that it
//! rolls back (T1173).

use super::{Browser, TxState, connect, editor, tx};

/// What to undo once the running `EXPLAIN ANALYZE` ends.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Guard {
    /// The statements that roll it back.
    undo: &'static [&'static str],
    /// Whether the explained statement writes, so the rollback is worth saying.
    writes: bool,
}

impl Browser {
    /// Before `sql`, an `EXPLAIN`, is sent: open what will be rolled back when
    /// it executes. `false`, with the reason on the status line, when that
    /// cannot be done and so it must not run.
    pub(super) fn guard_explain(&mut self, sql: &str, kind: connect::Kind) -> bool {
        self.explain_guard = None;
        if !tx::explain_executes(sql, kind) {
            return true;
        }
        // Which of it the server runs cannot be told, so neither can whether
        // it would stay inside the rollback.
        if kind == connect::Kind::Mysql && editor::mysql_reading_unsure(sql) {
            self.message = Some(t!("msg.db_explain_comment").to_string());
            return false;
        }
        // Only the first statement would be explained; a second one could
        // commit its way out of the rollback.
        if tx::several_statements(sql, kind) {
            self.message = Some(t!("msg.db_explain_several").to_string());
            return false;
        }
        let (open, undo): (&str, &'static [&'static str]) = match self.tx {
            TxState::None if !self.tx_unknown() => ("BEGIN", &["ROLLBACK"]),
            TxState::Open if !self.tx_unknown() => (
                "SAVEPOINT vix_explain",
                &[
                    "ROLLBACK TO SAVEPOINT vix_explain",
                    "RELEASE SAVEPOINT vix_explain",
                ],
            ),
            _ => {
                self.message = Some(t!("msg.db_explain_tx_unsure").to_string());
                return false;
            }
        };
        if let Err(e) = self.run_catalog(open) {
            self.message = Some(e.to_string());
            return false;
        }
        self.explain_guard = Some(Guard {
            undo,
            writes: editor::is_write_statement(sql),
        });
        true
    }

    /// Roll back what [`Self::guard_explain`] opened, if anything. Returns what
    /// to add to the status line: that a writing statement was rolled back, or
    /// why the rollback failed.
    pub(super) fn roll_back_explain(&mut self) -> Option<String> {
        let guard = self.explain_guard.take()?;
        for sql in guard.undo {
            if let Err(e) = self.run_catalog(sql) {
                self.tx_doubt.unknown = true;
                return Some(e.to_string());
            }
        }
        guard
            .writes
            .then(|| t!("msg.db_explain_rolled_back").to_string())
    }
}
