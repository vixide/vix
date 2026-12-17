//! Playing a parsed [`Script`] against a front end (T1037; `spec/test`,
//! "Scripted sessions").
//!
//! [`play`] knows the script language and nothing about any one front end:
//! a [`Host`] presses keys, runs actions, draws a frame and reads its
//! screen and state back. The terminal front end's host is the headless
//! one in [`super::headless`]; a desktop GUI implements the same trait over
//! its own window, so every front end plays the same scripts the same way.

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

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vix_input::KeyEvent;

use super::script::{Command, Expected, Script, keys_for_text};

/// A front end a script plays against. Each method returns once the App has
/// handled what it was given; [`Host::frame`] then ticks and redraws, and
/// only after that is a step done.
pub trait Host {
    /// Press one key.
    fn press(&mut self, key: KeyEvent);
    /// Run the action `id`; `false` (and nothing run) when no such action
    /// exists.
    fn run_action(&mut self, id: &str) -> bool;
    /// Ask the App to quit, as the user's quit command does.
    fn quit(&mut self);
    /// Whether the App has quit.
    fn ended(&self) -> bool;
    /// Run the App's background work and draw a frame.
    ///
    /// # Errors
    ///
    /// Why the frame could not be drawn.
    fn frame(&mut self) -> Result<(), String>;
    /// The last frame as text: one line per row, trailing blanks trimmed.
    fn screen(&self) -> String;
    /// The App's state as JSON (`spec/test`, "The state dump").
    fn state(&self) -> String;
    /// Wait at most `at_most` for background work to move on, before the
    /// next look at the screen. A host may return sooner.
    fn idle(&mut self, at_most: Duration);
}

/// A step that failed, and the 1-based line it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The script line.
    pub line: usize,
    /// What went wrong.
    pub kind: FailureKind,
}

/// What went wrong in a step.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FailureKind {
    /// `action` named an id no action has.
    UnknownAction(String),
    /// `wait-for` did not see its text in time.
    Timeout {
        /// The text waited for.
        text: String,
        /// The timeout, in milliseconds.
        ms: u128,
    },
    /// A screenshot or state file could not be written.
    Write {
        /// The file.
        path: PathBuf,
        /// The error.
        error: String,
    },
    /// A file `assert-file` reads could not be read.
    Read {
        /// The file.
        path: PathBuf,
        /// The error.
        error: String,
    },
    /// `assert-file` found other bytes.
    Differs {
        /// The file.
        path: PathBuf,
        /// The expected length in bytes.
        expected: usize,
        /// The found length in bytes.
        found: usize,
        /// The first byte offset where they differ.
        at: usize,
    },
    /// The App panicked while handling the step.
    Panic(String),
    /// The App had already quit before this step.
    Ended,
    /// `quit` left the App running (a question is open, say).
    QuitRefused,
    /// A frame could not be drawn.
    Frame(String),
}

impl fmt::Display for FailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::UnknownAction(id) => t!("msg.script_unknown_action", id = id),
            Self::Timeout { text, ms } => t!("msg.script_timeout", text = text, ms = ms),
            Self::Write { path, error } => {
                t!(
                    "msg.script_write_failed",
                    path = path.display(),
                    error = error
                )
            }
            Self::Read { path, error } => {
                t!(
                    "msg.script_read_failed",
                    path = path.display(),
                    error = error
                )
            }
            Self::Differs {
                path,
                expected,
                found,
                at,
            } => t!(
                "msg.script_file_differs",
                path = path.display(),
                expected = expected,
                found = found,
                at = at
            ),
            Self::Panic(message) => t!("msg.script_panic", message = message),
            Self::Ended => t!("msg.script_session_ended"),
            Self::QuitRefused => t!("msg.script_quit_refused"),
            Self::Frame(error) => t!("msg.script_frame_failed", error = error),
        };
        f.write_str(&text)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.line, self.kind)
    }
}

impl std::error::Error for Failure {}

/// The longest single pause of a `wait-for` before it looks at the screen
/// again; the host's own [`Host::idle`] may return sooner.
pub const WAIT_STEP: Duration = Duration::from_millis(20);

/// Play every step of `script` against `host`, in order, stopping at the
/// first that fails. Relative paths in the script are taken from `base`
/// (the script file's folder). A panic while a step runs is caught and
/// reported as that step's failure.
///
/// # Errors
///
/// The first step that failed.
pub fn play<H: Host>(script: &Script, host: &mut H, base: &Path) -> Result<(), Failure> {
    for step in &script.steps {
        let line = step.line;
        if host.ended() {
            return Err(Failure {
                line,
                kind: FailureKind::Ended,
            });
        }
        let outcome = catch_unwind(AssertUnwindSafe(|| run_step(&step.command, host, base)));
        let result =
            outcome.unwrap_or_else(|payload| Err(FailureKind::Panic(panic_text(&*payload))));
        result.map_err(|kind| Failure { line, kind })?;
    }
    Ok(())
}

/// The message of a caught panic.
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

/// Run one command and draw the frame that acknowledges it.
fn run_step<H: Host>(command: &Command, host: &mut H, base: &Path) -> Result<(), FailureKind> {
    match command {
        Command::Keys(keys) => {
            for key in keys {
                host.press(*key);
                frame(host)?;
            }
            Ok(())
        }
        Command::Type(text) => {
            for key in keys_for_text(text) {
                host.press(key);
            }
            frame(host)
        }
        Command::Action(id) => {
            if !host.run_action(id) {
                return Err(FailureKind::UnknownAction(id.clone()));
            }
            frame(host)
        }
        Command::WaitFor { text, timeout } => wait_for(host, text, *timeout),
        Command::Screenshot(path) => {
            let mut screen = host.screen();
            screen.push('\n');
            write_file(&base.join(path), &screen)
        }
        Command::State(path) => {
            let mut state = host.state();
            state.push('\n');
            write_file(&base.join(path), &state)
        }
        Command::AssertFile { path, expected } => assert_file(&base.join(path), expected, base),
        Command::Quit => {
            host.quit();
            frame(host)?;
            if host.ended() {
                Ok(())
            } else {
                Err(FailureKind::QuitRefused)
            }
        } // `Command` is non-exhaustive only for other crates.
    }
}

/// Draw a frame.
fn frame<H: Host>(host: &mut H) -> Result<(), FailureKind> {
    host.frame().map_err(FailureKind::Frame)
}

/// Draw frames until one row of the screen holds `text`, or fail once
/// `timeout` has passed: the wait is bounded, never a fixed pause.
fn wait_for<H: Host>(host: &mut H, text: &str, timeout: Duration) -> Result<(), FailureKind> {
    let start = Instant::now();
    loop {
        frame(host)?;
        if host.screen().lines().any(|row| row.contains(text)) {
            return Ok(());
        }
        let left = timeout.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Err(FailureKind::Timeout {
                text: text.to_string(),
                ms: timeout.as_millis(),
            });
        }
        host.idle(left.min(WAIT_STEP));
    }
}

/// Write `text` to `path`, making its folder.
fn write_file(path: &Path, text: &str) -> Result<(), FailureKind> {
    let fail = |e: std::io::Error| FailureKind::Write {
        path: path.to_path_buf(),
        error: e.to_string(),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(path, text).map_err(fail)
}

/// Read a file's bytes for `assert-file`.
fn read_file(path: &Path) -> Result<Vec<u8>, FailureKind> {
    std::fs::read(path).map_err(|e| FailureKind::Read {
        path: path.to_path_buf(),
        error: e.to_string(),
    })
}

/// Compare `path`'s bytes with what is expected.
fn assert_file(path: &Path, expected: &Expected, base: &Path) -> Result<(), FailureKind> {
    let found = read_file(path)?;
    let expected = match expected {
        Expected::Bytes(bytes) => bytes.clone(),
        Expected::SameAs(other) => read_file(&base.join(other))?,
    };
    if found == expected {
        return Ok(());
    }
    let at = found
        .iter()
        .zip(&expected)
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| found.len().min(expected.len()));
    Err(FailureKind::Differs {
        path: path.to_path_buf(),
        expected: expected.len(),
        found: found.len(),
        at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::script::parse;
    use vix_input::KeyCode;

    /// A host that records what it was asked and shows a fixed screen.
    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        screen: String,
        frames: usize,
        /// Frames after which the screen gains "ready".
        ready_after: Option<usize>,
        ended: bool,
        refuse_quit: bool,
    }

    impl Host for Fake {
        fn press(&mut self, key: KeyEvent) {
            assert!(key.code != KeyCode::Char('!'), "boom");
            self.log.push(format!("{:?}", key.code));
        }
        fn run_action(&mut self, id: &str) -> bool {
            self.log.push(id.to_string());
            id != "no.such"
        }
        fn quit(&mut self) {
            self.ended = !self.refuse_quit;
        }
        fn ended(&self) -> bool {
            self.ended
        }
        fn frame(&mut self) -> Result<(), String> {
            self.frames += 1;
            if self.ready_after.is_some_and(|n| self.frames > n) {
                self.screen = "top\n  ready  ".into();
            }
            Ok(())
        }
        fn screen(&self) -> String {
            self.screen.clone()
        }
        fn state(&self) -> String {
            "{\"version\":1}".into()
        }
        fn idle(&mut self, _at_most: Duration) {}
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-play-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn steps_run_in_order_with_a_frame_after_each() {
        let dir = temp("order");
        let script =
            parse("key a b\ntype Hi\naction file.save\nscreenshot s/shot.txt\nstate st.json\nquit")
                .unwrap();
        let mut host = Fake {
            screen: "row".into(),
            ..Fake::default()
        };
        play(&script, &mut host, &dir).unwrap();
        assert_eq!(
            host.log,
            [
                "Char('a')",
                "Char('b')",
                "Char('H')",
                "Char('i')",
                "file.save"
            ]
        );
        assert_eq!(host.frames, 5, "two keys, the typing, the action, the quit");
        assert_eq!(
            std::fs::read_to_string(dir.join("s/shot.txt")).unwrap(),
            "row\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("st.json")).unwrap(),
            "{\"version\":1}\n"
        );
        assert!(host.ended);
    }

    #[test]
    fn wait_for_draws_until_the_text_shows_or_times_out() {
        let dir = temp("wait");
        let mut host = Fake {
            ready_after: Some(3),
            ..Fake::default()
        };
        play(
            &parse("wait-for ready timeout=60000").unwrap(),
            &mut host,
            &dir,
        )
        .unwrap();
        assert_eq!(host.frames, 4);
        let mut host = Fake::default();
        let e = play(
            &parse("# x\nwait-for never timeout=30").unwrap(),
            &mut host,
            &dir,
        )
        .unwrap_err();
        assert_eq!(
            e,
            Failure {
                line: 2,
                kind: FailureKind::Timeout {
                    text: "never".into(),
                    ms: 30
                }
            }
        );
        assert!(e.to_string().starts_with("2: "));
    }

    #[test]
    fn failures_name_the_line_and_stop_the_script() {
        let dir = temp("fail");
        std::fs::write(dir.join("a.txt"), b"hello\n").unwrap();
        std::fs::write(dir.join("same.txt"), b"hello\n").unwrap();
        let run = |text: &str, host: &mut Fake| play(&parse(text).unwrap(), host, &dir);
        let mut host = Fake::default();
        assert_eq!(
            run(
                "assert-file a.txt \"hello\\n\"\nassert-file a.txt @same.txt",
                &mut host
            ),
            Ok(())
        );
        let cases: Vec<(&str, FailureKind)> = vec![
            (
                "action no.such",
                FailureKind::UnknownAction("no.such".into()),
            ),
            (
                "assert-file a.txt \"help\\n\"",
                FailureKind::Differs {
                    path: dir.join("a.txt"),
                    expected: 5,
                    found: 6,
                    at: 3,
                },
            ),
            (
                "assert-file a.txt \"hello\\n!\"",
                FailureKind::Differs {
                    path: dir.join("a.txt"),
                    expected: 7,
                    found: 6,
                    at: 6,
                },
            ),
            ("key !", FailureKind::Panic("boom".into())),
        ];
        for (text, kind) in cases {
            let mut host = Fake::default();
            let e = run(&format!("type x\n{text}\ntype never"), &mut host).unwrap_err();
            assert_eq!((e.line, &e.kind), (2, &kind), "{text}");
            assert!(
                !host.log.contains(&"Char('n')".to_string()),
                "stopped at the failure"
            );
            assert_ne!(e.kind.to_string(), "");
        }
        let mut host = Fake::default();
        let e = run("assert-file missing.txt \"\"", &mut host).unwrap_err();
        assert!(matches!(e.kind, FailureKind::Read { .. }));
        let e = run("assert-file a.txt @missing.txt", &mut host).unwrap_err();
        assert!(matches!(e.kind, FailureKind::Read { .. }));
        std::fs::write(dir.join("file"), b"").unwrap();
        let e = run("screenshot file/inside.txt", &mut host).unwrap_err();
        assert!(matches!(e.kind, FailureKind::Write { .. }), "{e}");

        let mut host = Fake {
            refuse_quit: true,
            ..Fake::default()
        };
        assert_eq!(
            run("quit", &mut host).unwrap_err().kind,
            FailureKind::QuitRefused
        );
        let mut host = Fake {
            ended: true,
            ..Fake::default()
        };
        assert_eq!(
            run("type x", &mut host).unwrap_err().kind,
            FailureKind::Ended
        );
        assert_ne!(FailureKind::Frame("x".into()).to_string(), "");
        assert_ne!(FailureKind::Panic(String::new()).to_string(), "");
    }
}
