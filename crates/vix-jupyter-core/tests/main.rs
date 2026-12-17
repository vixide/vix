//! One integration-test binary for `vix-jupyter-core`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-jupyter-core --test main <module>::`.

mod behavior;
mod notebooks;
mod properties;
