//! The assistant command line (`ai_provider = "cli"`): start it, read what it
//! prints, and keep the end of its error output to say why it failed.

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

use std::io::Read;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::super::{AiMsg, App, spawn_shell_on};

/// Cap on an AI CLI's captured stdout, so a runaway command cannot exhaust RAM.
const MAX_AI_CLI_OUTPUT: u64 = 16 * 1024 * 1024;

/// How long [`read_capped_and_reap`] sleeps between `try_wait` polls.
const AI_CLI_REAP_POLL: Duration = Duration::from_millis(20);

/// How much of the end of a failed command's error output is kept.
const ERROR_TAIL_BYTES: usize = 2048;

/// The longest error text shown in a message.
const ERROR_TAIL_CHARS: usize = 300;

impl App {
    /// Spawn the configured assistant CLI (`ai_command`) in a background thread
    /// and return the receiver its result arrives on. The command comes from the
    /// template, so the AI menu can drive any assistant, not just `claude`.
    ///
    /// Returns `None` (with a status message set) when the private temp input
    /// file cannot be written or the shell cannot start. `prompt` is the
    /// instruction and `text` the buffer or selection passed through that file.
    pub(in crate::app) fn spawn_ai_cli(
        &mut self,
        prompt: &str,
        text: &str,
    ) -> Option<Receiver<AiMsg>> {
        // A private, unpredictable temp file (0600, O_EXCL) so a local attacker
        // can't pre-plant a symlink at the name and redirect the write, nor read
        // the buffer contents left behind in a shared /tmp.
        // The guard deletes the file when the reader thread is done with it,
        // when the spawn below fails, or (`App::on_exit`) on quit.
        let Ok(tmp) = crate::fileops::PrivateTempFile::create("vix-ai", text.as_bytes()) else {
            self.status = t!("status.ai_no_input").to_string();
            return None;
        };
        let tmp = Arc::new(tmp);
        let path = tmp.path().display().to_string();
        // `ai_command_line` redirects the command's own stdin from `path`
        // unless the template uses `{file}`, so Vix's stdin is never read; it
        // is closed rather than inherited (T547).
        let cmd = self.settings.ai_command_line(prompt, &path);
        // The AI CLI is the user's own tool, signed in on this machine, and its
        // prompt file is a local temp file: it always runs here, even when the
        // workspace is remote (T712). There, it runs in the temp directory,
        // since the workspace root is not a local directory.
        let local = crate::authority::LocalAuthority;
        let dir = if crate::authority::current().name() == "local" {
            self.root.clone()
        } else {
            std::env::temp_dir()
        };
        let piped = std::process::Stdio::piped();
        let mut child = match spawn_shell_on(&local, &cmd, &dir, false, piped) {
            Ok(c) => c,
            Err(e) => {
                self.messages
                    .error(t!("msg.command_failed", error = e).to_string());
                return None;
            }
        };
        let (stdout, stderr) = (child.stdout.take()?, child.stderr.take());
        let errors = stderr.map(error_tail);
        let child = Arc::new(Mutex::new(child));
        self.ai_cli.add(&child, &tmp);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let (out, status) = read_capped_and_reap(stdout, &child, MAX_AI_CLI_OUTPUT);
            // The input file is no longer needed once the CLI has exited.
            drop(tmp);
            let success = status.and_then(|s| s.code()) == Some(0);
            // Normalize CRLF to LF unconditionally, not `cfg(windows)`-gated:
            // a Windows console command's text-mode output can be
            // CRLF-terminated regardless of what actually produced it (T547),
            // and no downstream consumer (the diff view, the buffer) wants a
            // visible `\r` in text that's conceptually just lines.
            let _ = tx.send(match out {
                Some(out) if success => AiMsg::Done(out.replace("\r\n", "\n")),
                // A process left holding the pipe is not waited for.
                _ => AiMsg::Failed(
                    errors.and_then(|e| e.recv_timeout(Duration::from_secs(1)).ok().flatten()),
                ),
            });
        });
        Some(rx)
    }
}

/// Drain `stderr` on its own thread, so the command never blocks on it, and
/// send the end of it as one line when it closes.
fn error_tail(mut stderr: std::process::ChildStderr) -> Receiver<Option<String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut tail = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut chunk) {
            tail.extend_from_slice(chunk.get(..n).unwrap_or_default());
            let extra = tail.len().saturating_sub(ERROR_TAIL_BYTES);
            tail.drain(..extra);
        }
        let _ = tx.send(one_line(&String::from_utf8_lossy(&tail)));
    });
    rx
}

/// The last lines of `text` joined into one, without control characters.
fn one_line(text: &str) -> Option<String> {
    let line = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    let line: String = line.chars().filter(|c| !c.is_control()).collect();
    let skip = line.chars().count().saturating_sub(ERROR_TAIL_CHARS);
    let line: String = line.chars().skip(skip).collect();
    (!line.is_empty()).then_some(line)
}

/// Read an AI CLI's `stdout` (at most `cap` bytes), then reap `child`.
///
/// Returns the output -- `None` when reading failed, it was not UTF-8, or it
/// went past `cap` -- and the exit status (`None` when it could not be read).
/// Past the cap the child is killed: it would otherwise block writing to a
/// pipe nobody reads and never exit. The child's lock is never held across a
/// blocking call (it polls `try_wait`, sleeping between polls with the lock
/// released), so [`App::on_exit`] can always take it to `kill()` the child --
/// the same rule [`App::cancel_command`] documents for shell commands.
fn read_capped_and_reap(
    stdout: impl std::io::Read,
    child: &std::sync::Mutex<std::process::Child>,
    cap: u64,
) -> (Option<String>, Option<std::process::ExitStatus>) {
    let lock = || {
        child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let mut bytes = Vec::new();
    // One byte past the cap tells "exactly `cap` bytes" from "more".
    let read_ok = stdout
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_ok();
    let over_cap = u64::try_from(bytes.len()).map_or(true, |n| n > cap);
    if over_cap {
        let _ = lock().kill();
    }
    let status = loop {
        // Bound first, so the guard is dropped before the sleep below.
        let polled = lock().try_wait();
        match polled {
            Ok(Some(status)) => break Some(status),
            Ok(None) => std::thread::sleep(AI_CLI_REAP_POLL),
            Err(_) => break None,
        }
    };
    let out = (read_ok && !over_cap)
        .then(|| String::from_utf8(bytes).ok())
        .flatten();
    (out, status)
}

#[cfg(test)]
#[cfg(all(unix, feature = "tasks"))]
mod tests {
    use super::*;
    use crate::app::cov4::*;
    use std::sync::mpsc;

    /// A child running `script` under `sh`, its stdout piped, started the
    /// way `spawn_ai_cli` starts the AI CLI (`spawn_shell_on`).
    fn sh_child(
        script: &str,
    ) -> (
        std::process::ChildStdout,
        std::sync::Mutex<std::process::Child>,
    ) {
        let mut child = spawn_shell_on(
            &crate::authority::LocalAuthority,
            script,
            &vix_fileops::user_dirs::temp_dir(),
            false,
            std::process::Stdio::null(),
        )
        .unwrap();
        let stdout = child.stdout.take().unwrap();
        (stdout, std::sync::Mutex::new(child))
    }

    #[test]
    fn ai_cli_reader_returns_output_and_status_of_a_normal_run() {
        let (stdout, child) = sh_child("printf 'hi\\n'");
        let (out, status) = read_capped_and_reap(stdout, &child, 1024);
        assert_eq!(out.as_deref(), Some("hi\n"));
        assert_eq!(status.and_then(|s| s.code()), Some(0));
    }

    #[test]
    fn ai_cli_reader_kills_a_child_that_writes_past_the_cap() {
        // `yes` never stops on its own: without the kill this never returns.
        let (stdout, child) = sh_child("exec yes");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read_capped_and_reap(stdout, &child, 4096));
        });
        let (out, status) = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the capped child is killed and reaped");
        assert_eq!(out, None, "output past the cap is not used");
        assert_ne!(status.and_then(|s| s.code()), Some(0));
    }

    #[test]
    fn ai_cli_reader_never_holds_the_child_lock_while_waiting() {
        // Closes its stdout and keeps running: the reader is then reaping.
        let (stdout, child) = sh_child("exec >&-; exec sleep 30");
        let child = std::sync::Arc::new(child);
        let reader_child = std::sync::Arc::clone(&child);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read_capped_and_reap(stdout, &reader_child, 1024));
        });
        // Give the reader time to reach its reaping loop.
        std::thread::sleep(std::time::Duration::from_millis(300));
        // What `App::on_exit` does: take the lock and kill. Polled with
        // `try_lock` so a reader that held the lock fails here, not hangs.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Ok(mut guard) = child.try_lock() {
                guard.kill().unwrap();
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the reader held the child lock while waiting"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (_, status) = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the killed child is reaped");
        assert_ne!(status.and_then(|s| s.code()), Some(0));
    }

    /// An AI command that waits for `stop` to exist, then prints its input.
    fn ai_waiting_on(app: &mut App, stop: &std::path::Path) {
        let stop = stop.display().to_string().replace('\'', "'\\''");
        app.settings.ai_command =
            format!("while [ ! -e '{stop}' ]; do sleep 0.05; done; cat {{file}}");
    }

    #[test]
    fn the_ai_prompt_file_goes_when_the_cli_ends_and_on_exit() {
        let dir = temp("ai-temp");
        let stop = dir.join("stop");
        let mut app = app_at(&dir);
        ai_waiting_on(&mut app, &stop);
        let rx = app.spawn_ai_cli("p", "hello").expect("the CLI starts");
        let path = app.ai_cli.prompt_file().unwrap().path().to_path_buf();
        assert!(path.exists(), "the CLI reads it while it runs");
        std::fs::write(&stop, "").unwrap();
        let msg = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("the CLI finishes");
        assert!(matches!(msg, AiMsg::Done(ref s) if s == "hello"));
        assert!(!path.exists(), "removed once the CLI has exited");
        assert!(app.ai_cli.prompt_file().is_none());

        // Quitting while the CLI still runs removes it too.
        std::fs::remove_file(&stop).unwrap();
        let _rx = app.spawn_ai_cli("p", "again").expect("the CLI starts");
        let path = app.ai_cli.prompt_file().unwrap().path().to_path_buf();
        assert!(path.exists());
        app.on_exit();
        assert!(!path.exists(), "removed on exit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_command_says_why() {
        let dir = temp("ai-stderr");
        let mut app = app_at(&dir);
        app.settings.ai_command = "echo first >&2; echo 'not signed in' >&2; exit 3".to_string();
        let rx = app.spawn_ai_cli("p", "text").expect("the CLI starts");
        let msg = rx.recv_timeout(Duration::from_secs(30)).expect("it ends");
        assert!(
            matches!(msg, AiMsg::Failed(Some(ref why)) if why == "first | not signed in"),
            "the error output is the reason"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn error_text_is_one_short_line() {
        assert_eq!(one_line("  \n\n"), None);
        assert_eq!(one_line("a\n\u{1b}[31mb\n").as_deref(), Some("a | [31mb"));
        let long = "x".repeat(1000);
        assert_eq!(one_line(&long).map(|l| l.len()), Some(ERROR_TAIL_CHARS));
    }
}
