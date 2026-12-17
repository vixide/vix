//! One integration-test binary for `vix-cowork-net`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-cowork-net --test main <module>::`.

mod errors_r3;
mod loopback;
mod net_r3;
