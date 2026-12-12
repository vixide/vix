//! Finding the `git` program (T997): on this machine's `PATH` only, never
//! the current directory, and whether there is one at all.

use std::ffi::OsString;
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
