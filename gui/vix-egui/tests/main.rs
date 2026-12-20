//! One integration-test binary for `vix-egui`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with
//! `cargo test --manifest-path gui/Cargo.toml -p vix-egui --test main <module>::`.

#[cfg(unix)]
mod crash_report;
mod version;
