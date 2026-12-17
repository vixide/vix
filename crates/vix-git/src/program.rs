//! Finding the `git` program (T997): on this machine's `PATH` only, never
//! the current directory, and whether there is one at all; and reading what
//! it prints within a bound (T1004).

use std::ffi::OsString;
use std::io::Read;
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;

#[cfg(feature = "process")]
/// Absolute path to the `git` executable, resolved from `PATH` exactly once.
///
/// Every git runner sets `current_dir(dir)` to the opened repository, which is
/// attacker-controllable content. On Windows, `Command::new("git")` (a bare
/// name) is resolved by `CreateProcessW` using a search order that includes the
/// child's current directory — so a repo shipping a `git.exe`/`git.bat` in its
/// root would run that planted binary. Resolving against `PATH` only (never the
/// cwd) closes this binary-planting vector. Falls back to the bare name if the
/// lookup fails (behaviour unchanged on systems where `git` isn't on `PATH`).
pub(crate) fn git_program() -> &'static OsString {
    static PROG: OnceLock<OsString> = OnceLock::new();
    PROG.get_or_init(|| which_on_path("git").unwrap_or_else(|| "git".into()))
}

#[cfg(feature = "process")]
/// Find `name` within a `PATH`-formatted string, using Windows `PATHEXT`
/// semantics when `windows` is true. Never consults empty segments (cwd).
pub(crate) fn which_on_path_in(
    name: &str,
    path: &std::ffi::OsStr,
    windows: bool,
    pathext: Option<&str>,
) -> Option<OsString> {
    let exts: Vec<String> = if windows {
        pathext
            .unwrap_or(".EXE")
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(path) {
        if dir.as_os_str().is_empty() {
            continue; // an empty PATH entry means cwd — never search it
        }
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate.into_os_string());
            }
        }
    }
    None
}

#[cfg(feature = "process")]
/// Find `name` on `PATH` (honouring `PATHEXT` on Windows), returning its
/// absolute path. Never consults the current directory.
pub(crate) fn which_on_path(name: &str) -> Option<OsString> {
    let path = std::env::var_os("PATH")?;
    let pathext = std::env::var("PATHEXT").ok();
    which_on_path_in(name, &path, cfg!(windows), pathext.as_deref())
}

#[cfg(feature = "process")]
/// Whether a `git` program can run here (T997): on this machine, one on
/// `PATH`; under any other authority, assumed so, since that side resolves
/// `git` on its own `PATH` and a failure there is reported as such. Without
/// it, [`crate::is_repo`] is false for every folder, so a caller tells "git is not
/// installed" apart from "not a repository" with this.
#[must_use]
pub fn installed() -> bool {
    vix_authority::current().name() != "local" || which_on_path("git").is_some()
}

/// The most of git's output Vix reads (T1004, rule 5 of
/// `spec/external-programs`): far past any status, log page, diff or file
/// Vix asks for, and short of what would exhaust memory.
pub(crate) const MAX_OUTPUT: u64 = 256 << 20;

/// The most of git's error text Vix keeps; the rest is read and dropped.
pub(crate) const MAX_STDERR: u64 = 64 << 10;

/// [`Command::output`] for git, within [`MAX_OUTPUT`] and [`MAX_STDERR`]:
/// stdin closed, stdout and stderr piped.
///
/// # Errors
/// The spawn's error, or [`wait_capped`]'s.
pub(crate) fn output(mut cmd: Command) -> std::io::Result<Output> {
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    wait_capped(child)
}

/// [`Child::wait_with_output`] within [`MAX_OUTPUT`] and [`MAX_STDERR`].
///
/// # Errors
/// A read or wait error, or, when git prints more than the cap, an error
/// saying so (git is stopped; nothing it printed is used).
pub(crate) fn wait_capped(child: Child) -> std::io::Result<Output> {
    wait_capped_with(child, MAX_OUTPUT, MAX_STDERR)
}

/// [`wait_capped`] with the caps given, for tests.
fn wait_capped_with(mut child: Child, out_cap: u64, err_cap: u64) -> std::io::Result<Output> {
    let err_pipe = child.stderr.take();
    let stderr = std::thread::spawn(move || {
        let mut kept = Vec::new();
        if let Some(mut pipe) = err_pipe {
            let _ = (&mut pipe).take(err_cap).read_to_end(&mut kept);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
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
        return Err(std::io::Error::other(format!(
            "git printed more than {} MiB; Vix stopped reading",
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
#[cfg(unix)] // every test here needs a Unix shell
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
    fn git_output_and_error_text_are_capped() {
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
