//! Scripted sessions (T1037; `spec/test`, "Scripted sessions"): a plain
//! text script of keys, typed text, actions, waits on screen text,
//! screenshots, state dumps and file checks, played against a real App.
//!
//! - [`script`] parses the language; it knows no front end.
//! - [`player`] plays a parsed script against any front end through the
//!   [`Host`] trait, catching a panic and naming the failing line.
//! - [`headless`] is the terminal front end's host: `vix --script FILE`
//!   on an offscreen screen, with no terminal needed.
//!
//! The desktop GUIs depend on this crate, so they can implement [`Host`]
//! over their own window and play the very same scripts.

pub mod headless;
pub mod player;
pub mod script;

pub use headless::{Headless, known_action, run_cli, run_script};
pub use player::{Failure, FailureKind, Host, play};
pub use script::{Command, Expected, ParseError, ParseErrorKind, Script, Step, parse};
