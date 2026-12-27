//! One integration-test binary for `vix-authority`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-authority --test main <module>::`.

#[cfg(all(unix, feature = "ssh"))]
#[path = "support/script.rs"]
mod script;

mod agent;
mod agent_edges;
mod api_misc;
mod conformance;
mod conformance_failures;
mod container;
mod spec_r3;
mod ssh;
mod ssh_agent;
mod ssh_save;
