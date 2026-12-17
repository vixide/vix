//! One integration-test binary for `vix-hl7`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-hl7 --test main <module>::`.

mod loopback;
mod robustness;
mod tls_loopback;
mod wire_fixtures;
