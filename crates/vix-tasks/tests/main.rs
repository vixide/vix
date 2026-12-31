//! One integration-test binary for `vix-tasks`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-tasks --test main <module>::`.

#[cfg(unix)]
#[path = "support/script.rs"]
mod script;

mod cmake_stub;
mod locate_props;
mod matcher_fixtures;
mod run_config_exec;
mod shell_word;
#[cfg(unix)]
mod workspace_pipes;
