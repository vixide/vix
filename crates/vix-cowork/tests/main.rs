//! One integration-test binary for `vix-cowork`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-cowork --test main <module>::`.

mod converge;
mod errors_r3;
mod session_r3;
