//! One integration-test binary for `vix-org-table`: every file in `tests/`
//! is a module here, so the crate links one test binary instead of one per
//! file. Run one file's tests with
//! `cargo test -p vix-org-table --test main <module>::`.

mod coverage_r3;
mod demo_tasks;
mod goldens;
