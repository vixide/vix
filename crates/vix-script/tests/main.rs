//! One integration-test binary for `vix-script`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-script --test main <module>::`.

mod plugins;
mod pure_r3;
mod sandbox;
mod translations;
