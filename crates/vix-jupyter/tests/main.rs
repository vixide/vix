//! One integration-test binary for `vix-jupyter`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-jupyter --test main <module>::`.

#[cfg(all(unix, feature = "process"))]
#[path = "support/script.rs"]
mod script;

#[cfg(feature = "process")]
mod fake_kernel;
#[cfg(feature = "process")]
mod ipykernel_smoke;
#[cfg(feature = "process")]
mod launched_kernel;
#[cfg(feature = "process")]
mod scripted_kernel;
