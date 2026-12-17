//! One integration-test binary for `vix-git-graph`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-git-graph --test main <module>::`.

// The repository tests drive the real `git` through the `process` feature.
#[cfg(feature = "process")]
mod git;
mod lanes;
