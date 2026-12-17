//! One integration-test binary for `vix-oci`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-oci --test main <module>::`.

#[cfg(all(unix, feature = "process"))]
#[path = "support/script.rs"]
mod script;

// The fake-engine tests run a stand-in engine through the `process` runner.
#[cfg(feature = "process")]
mod fake_engine;
mod parse;
