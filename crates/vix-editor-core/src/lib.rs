//! Vix's fully-custom terminal code-editor widget.
//!
//! The buffer + Tree-sitter highlighting + undo/redo *engine* (`code`, `history`,
//! `selection`, `utils`) and the editing *operations* (`actions`) are reused from
//! Vix's earlier editor crate; the *widget* layer — editor state, input, mouse,
//! and the soft-wrap renderer — is owned here. Grammars are optional behind the
//! crate's `lang-*` Cargo features. Lint configuration (pedantic + the targeted
//! exceptions) is inherited from the crate root (`lib.rs`).

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

pub mod actions;
pub mod click;
pub mod code;
pub mod editor;
pub mod editor_input;
pub mod history;
pub mod multicursor;
pub mod named;
pub mod offset;
pub mod org_highlight;
pub mod remote;
pub mod render;
pub mod selection;
pub mod textobject;
pub mod utils;
pub mod virtual_text;

// Vix-owned modules, held to crate-wide `clippy::pedantic`: the soft-wrap layout
// + renderer, bracket matching, and line ops.
mod brackets;
mod lens;
mod lines;
mod shown;
mod undo_steps;
use shown::{control_picture, shown_char};
#[cfg(test)]
mod line_breaks_tests;
#[cfg(test)]
mod line_ending_tests;
mod wrap;
