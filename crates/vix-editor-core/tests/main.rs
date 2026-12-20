//! One integration-test binary for `vix-editor-core`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-editor-core --test main <module>::`.

mod buffer_props;
mod session_replay;
mod undo_props;
