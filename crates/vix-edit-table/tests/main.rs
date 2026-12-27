//! One integration-test binary for `vix-edit-table`: every file in `tests/`
//! is a module here, so the crate links one test binary instead of one per
//! file. Run one file's tests with
//! `cargo test -p vix-edit-table --test main <module>::`.

mod dialect;
mod r4;
mod virtual_scroll;
