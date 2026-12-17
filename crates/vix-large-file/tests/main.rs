//! One integration-test binary for `vix-large-file`: every file in `tests/` is a
//! module here, so the crate links one test binary instead of one per file.
//! Run one file's tests with `cargo test -p vix-large-file --test main <module>::`.

mod viewer;
mod viewer_cov4;
mod viewer_more;
