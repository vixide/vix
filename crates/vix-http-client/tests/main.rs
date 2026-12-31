//! One integration-test binary for `vix-http-client`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-http-client --test main <module>::`.

mod capped;
#[cfg(unix)]
mod env_pipes;
mod plain_cookie;
mod socket;
mod timeouts;
