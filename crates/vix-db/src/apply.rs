//! Applying staged grid changes (`W`, T777) without ending a transaction the
//! user opened (T1164).
//!
//! Outside a transaction the batch runs in one of its own. Inside one it runs
//! under a savepoint and commits nothing. Where the transaction's state is not
//! known, or it has failed, nothing runs. Either way every row to be updated or
//! deleted is read again — inside the same transaction as the writes, and
//! locked where the engine can — and compared with what the grid loaded.

use super::{Browser, TxState, connect, staging};

/// How a finished batch stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Applied {
    /// Committed.
    Committed,
    /// Made inside the user's transaction, which is still open.
    InTransaction,
}

/// The statements that open, close and undo the batch's own unit of work.
struct Unit {
    open: &'static str,
    close: &'static str,
    undo: &'static [&'static str],
    applied: Applied,
}

/// Outside a transaction: one of the batch's own. `SQLite` takes its write lock
/// at once, so no one writes between the check and the change.
fn own_transaction(kind: connect::Kind) -> Unit {
    Unit {
        open: if kind == connect::Kind::Sqlite {
            "BEGIN IMMEDIATE"
        } else {
            "BEGIN"
        },
        close: "COMMIT",
        undo: &["ROLLBACK"],
        applied: Applied::Committed,
    }
}

/// Inside the user's transaction: a savepoint, so a failure undoes the batch
/// and nothing else.
const SAVEPOINT: Unit = Unit {
    open: "SAVEPOINT vix_apply",
    close: "RELEASE SAVEPOINT vix_apply",
    undo: &[
        "ROLLBACK TO SAVEPOINT vix_apply",
        "RELEASE SAVEPOINT vix_apply",
    ],
    applied: Applied::InTransaction,
};

/// A conflict check that also locks the row it reads, where the engine can.
/// Without the lock `MySQL` would read the transaction's own snapshot, not
/// what is there now.
fn locking(kind: connect::Kind, select: &str) -> String {
    match kind {
        connect::Kind::Postgres | connect::Kind::Mysql => format!("{select} FOR UPDATE"),
        connect::Kind::Sqlite => select.to_string(),
    }
}

impl Browser {
    /// Run every statement as one unit. A conflict, any error, or a statement
    /// that affects other than exactly one row undoes the whole batch, says why
    /// in `self.message` and returns `None`.
    pub(super) fn apply_staged(
        &mut self,
        statements: &[staging::Statement],
        kind: connect::Kind,
    ) -> Option<Applied> {
        let unit = match self.tx {
            TxState::None if !self.tx_unknown() => own_transaction(kind),
            TxState::Open if !self.tx_unknown() => SAVEPOINT,
            _ => {
                self.message = Some(t!("msg.db_apply_tx_unsure").to_string());
                return None;
            }
        };
        if let Err(e) = self.run_sql(unit.open) {
            self.tx_refused(&e.to_string());
            self.message = Some(e.to_string());
            return None;
        }
        if !self.check_conflicts(statements, kind) {
            self.undo(unit.undo);
            return None;
        }
        for stmt in statements {
            let failure = match self.exec_sql(&stmt.sql) {
                Ok(1) => None,
                Ok(count) => Some(
                    t!(
                        "msg.db_edit_not_one_row",
                        count = count,
                        sql = stmt.sql.clone()
                    )
                    .to_string(),
                ),
                Err(e) => Some(e.to_string()),
            };
            if let Some(message) = failure {
                self.undo(unit.undo);
                self.message = Some(message);
                return None;
            }
        }
        if let Err(e) = self.run_sql(unit.close) {
            self.undo(unit.undo);
            self.message = Some(e.to_string());
            return None;
        }
        Some(unit.applied)
    }

    /// Undo the batch. An undo that fails leaves the transaction unknown,
    /// unless the refusal says there is none (a trigger's `RAISE(ROLLBACK)`).
    fn undo(&mut self, statements: &[&str]) {
        for sql in statements {
            if let Err(e) = self.run_sql(sql) {
                self.tx_doubt.unknown = true;
                self.tx_refused(&e.to_string());
            }
        }
    }

    /// Re-read every row an `UPDATE` or `DELETE` will touch and compare it with
    /// the values loaded into the grid (optimistic conflict check). Sets
    /// `self.message` and returns `false` on the first conflict or read error.
    fn check_conflicts(&mut self, statements: &[staging::Statement], kind: connect::Kind) -> bool {
        for check in statements.iter().filter_map(|s| s.check.as_ref()) {
            match self.run_catalog(&locking(kind, &check.sql)) {
                Ok((_, rows)) => {
                    let live = rows.first().cloned().unwrap_or_default();
                    let changed = check
                        .columns
                        .iter()
                        .enumerate()
                        .find(|(i, _)| live.get(*i) != check.expected.get(*i));
                    if let Some((_, column)) = changed {
                        self.message =
                            Some(t!("msg.db_edit_conflict", column = column.clone()).to_string());
                        return false;
                    }
                }
                Err(e) => {
                    self.message = Some(e.to_string());
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_servers_lock_the_checked_row() {
        let select = "SELECT a FROM t WHERE id = 1";
        for kind in [connect::Kind::Postgres, connect::Kind::Mysql] {
            assert_eq!(locking(kind, select), format!("{select} FOR UPDATE"));
        }
        assert_eq!(locking(connect::Kind::Sqlite, select), select);
        assert_eq!(
            own_transaction(connect::Kind::Sqlite).open,
            "BEGIN IMMEDIATE"
        );
        assert_eq!(own_transaction(connect::Kind::Mysql).open, "BEGIN");
    }
}
