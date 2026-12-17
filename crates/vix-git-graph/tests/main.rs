//! One integration-test binary for `vix-git-graph`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-git-graph --test main <module>::`.

#[cfg(feature = "process")]
mod git;
mod lanes;
