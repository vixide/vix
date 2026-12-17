//! Reading a remote script's output within a bound (T1004, rule 5 of
//! `spec/external-programs`): every file read, listing and probe of the
//! shell authorities comes back through it.

use std::io::{self, Read};
use std::process::{Child, Output};

/// The most of a script's output read: the largest text file Vix will ever
/// open (`vix_fileops::HARD_MAX_TEXT_BYTES`, 1 GiB), so no read Vix makes is
/// cut, and a remote side that never stops printing cannot fill memory.
pub(crate) const MAX_OUTPUT: u64 = vix_fileops::HARD_MAX_TEXT_BYTES;

/// The most of a script's error text kept; the rest is read and dropped.
pub(crate) const MAX_STDERR: u64 = 64 << 10;

/// [`std::process::Command::output`] within [`MAX_OUTPUT`] and
/// [`MAX_STDERR`]: stdout is piped here; stdin and stderr are the caller's
/// (inherited for an interactive connect, so `ssh` can prompt).
///
/// # Errors
/// The spawn's error, or [`wait_capped`]'s.
pub(crate) fn run(cmd: &mut std::process::Command) -> io::Result<Output> {
    wait_capped(cmd.stdout(std::process::Stdio::piped()).spawn()?)
}

/// [`Child::wait_with_output`] within [`MAX_OUTPUT`] and [`MAX_STDERR`].
///
/// # Errors
/// A read or wait error, or, past [`MAX_OUTPUT`], an error saying so (the
/// transport is stopped; nothing it printed is used).
pub(crate) fn wait_capped(child: Child) -> io::Result<Output> {
    wait_capped_with(child, MAX_OUTPUT, MAX_STDERR)
}

/// [`wait_capped`] with the caps given, for tests.
fn wait_capped_with(mut child: Child, out_cap: u64, err_cap: u64) -> io::Result<Output> {
    let err_pipe = child.stderr.take();
    let stderr = std::thread::spawn(move || {
        let mut kept = Vec::new();
        if let Some(mut pipe) = err_pipe {
            let _ = (&mut pipe).take(err_cap).read_to_end(&mut kept);
            let _ = io::copy(&mut pipe, &mut io::sink());
        }
        kept
    });
    let mut stdout = Vec::new();
    if let Some(pipe) = child.stdout.take() {
        pipe.take(out_cap.saturating_add(1))
            .read_to_end(&mut stdout)?;
    }
    if u64::try_from(stdout.len()).unwrap_or(u64::MAX) > out_cap {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stderr.join();
        return Err(io::Error::other(format!(
            "the remote side printed more than {} MiB; Vix stopped reading",
            out_cap >> 20
        )));
    }
    let status = child.wait()?;
    let stderr = stderr.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
#[cfg(unix)] // every test here needs a Unix shell or file mode
mod tests {
    use super::wait_capped_with;
    use std::process::{Command, Stdio};

    fn sh(script: &str) -> std::process::Child {
        Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh runs")
    }

    /// T1004: output within the cap is read whole; past it the run is an
    /// error that says so; error text is cut to its cap and the rest drained.
    #[cfg(unix)]
    #[test]
    fn script_output_and_error_text_are_capped() {
        let out = wait_capped_with(sh("printf 0123456789"), 10, 10).expect("within the cap");
        assert_eq!(out.stdout, b"0123456789");
        let err = wait_capped_with(sh("head -c 3000000 /dev/zero"), 1 << 20, 10)
            .expect_err("over the cap");
        assert!(err.to_string().contains("more than 1 MiB"), "{err}");
        let out = wait_capped_with(sh("head -c 200000 /dev/zero >&2; printf ok"), 10, 5)
            .expect("stderr past its cap is drained, not an error");
        assert_eq!(out.stdout, b"ok");
        assert_eq!(out.stderr.len(), 5);
    }
}
