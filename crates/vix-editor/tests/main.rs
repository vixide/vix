//! One integration-test binary for `vix-editor`: every file in `tests/` but
//! `untitled_locale.rs` is a module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-editor --test main <module>::`.

#[cfg(all(unix, feature = "pdf"))]
#[path = "support/script.rs"]
mod script;

mod disk_versions;
mod editor_api;
mod pdf;
#[cfg(feature = "pdf")]
#[path = "support/poppler.rs"]
mod poppler;
mod reload_fifo;
mod tabless_and_image;

// `untitled_locale` sets the process-wide locale, so it is a binary of its
// own (the `[[test]]` entry of that name), never a module here.
