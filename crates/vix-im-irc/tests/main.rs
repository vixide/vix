//! One integration-test binary for `vix-im-irc`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-im-irc --test main <module>::`.

mod fake_server;
mod props;
