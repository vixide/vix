//! One integration-test binary for `vix-git`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-git --test main <module>::`.

mod checked_out;
mod conflict_stages;
mod guarded;
mod index_refresh;
mod rebase;
mod runners_r3;
mod scope_status;
mod stash_worktree;
