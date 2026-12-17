//! One integration-test binary for `vix-editor`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-editor --test main <module>::`.

#[cfg(all(unix, feature = "pdf"))]
#[path = "support/script.rs"]
mod script;

mod editor_api;
mod pdf;
mod reload_fifo;
mod tabless_and_image;
mod untitled_locale;
