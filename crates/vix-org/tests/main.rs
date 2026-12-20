//! One integration-test binary for `vix-org`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-org --test main <module>::`.

mod demo_draft;
mod demo_tasks;
mod goldens;
