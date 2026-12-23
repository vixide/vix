//! The git runs Vix makes without being asked (T1087): the status behind the
//! branch and the change marks, its index refresh, and the inline blame.
//!
//! Git's configuration can name programs, and a copied or unpacked repository
//! brings its own `.git/config` along. Reading a changed file runs its
//! filter's `clean` command, blame runs `textconv`, writing an index runs a
//! hook, and a missing object of a partial clone runs a fetch. In a workspace
//! nobody trusted these runs therefore go through a [`Guard`], which switches
//! all of that off. A run the user chose from a menu is git as they set it up.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::{
    BlameLine, FileStatus, Filters, GitError, NO_LAZY_FETCH, PathScope, git_command,
    git_command_env, git_output, index_refresh, locate, parse_blame_porcelain, parse_status,
    program, relative_to_prefix, repo_target,
};

/// How to run git around one directory: as configured, or with every program
/// the configuration names switched off.
pub(crate) struct Guard {
    /// The global options that switch them off, or `None` to run them.
    off: Option<Vec<String>>,
}

impl Guard {
    /// The guard for `dir`. With [`Filters::Refuse`] it asks git for the
    /// filters and hooks configured there (one process), since each can only
    /// be switched off by name. `None` when git cannot say, or when one of the
    /// names cannot be given to `-c`: then nothing may run at all.
    pub(crate) fn new(dir: &Path, filters: Filters) -> Option<Self> {
        if filters == Filters::Run {
            return Some(Self { off: None });
        }
        let query = ["config", "-z", "--name-only", "--get-regexp", KEYS];
        let out = git_output(git_command(dir, &query).ok()?).ok()?;
        let keys = match out.status.code() {
            Some(0) => out.stdout,
            Some(1) => Vec::new(), // none configured
            _ => return None,
        };
        Some(Self {
            off: Some(switched_off(&keys)?),
        })
    }

    /// The git command for `args` in `dir` under this guard.
    pub(crate) fn command(
        &self,
        dir: &Path,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> std::io::Result<Command> {
        let Some(off) = &self.off else {
            return git_command_env(dir, args, env);
        };
        let all: Vec<&str> = off
            .iter()
            .map(String::as_str)
            .chain(args.iter().copied())
            .collect();
        let env: Vec<(&str, &str)> = env.iter().copied().chain([NO_LAZY_FETCH]).collect();
        git_command_env(dir, &all, &env)
    }

    /// Run `args` in `dir`; trimmed stdout, or `None` on any failure.
    pub(crate) fn stdout(&self, dir: &Path, args: &[&str]) -> Option<String> {
        let out = git_output(self.command(dir, args, &[]).ok()?).ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    }
}

/// The configuration keys that name a filter or a hook.
const KEYS: &str = r"^(filter|hook)\.";

/// The options that switch off every filter and hook in `keys`, the output of
/// `git config -z --name-only --get-regexp` with [`KEYS`]. The last value of a
/// key wins, and `-c` comes last. `None` when a name cannot be given to `-c`:
/// one with `=` would name another key, and one that is not UTF-8 would not
/// match.
fn switched_off(keys: &[u8]) -> Option<Vec<String>> {
    let mut settings = vec!["core.hooksPath=/dev/null".to_string()];
    let mut seen = BTreeSet::new();
    for key in keys.split(|&b| b == 0).filter(|k| !k.is_empty()) {
        let key = std::str::from_utf8(key).ok()?;
        let Some((driver, _variable)) = key.rsplit_once('.') else {
            continue;
        };
        // `filter.clean` names no driver, so git ignores it too.
        if !driver.contains('.') || !seen.insert(driver) {
            continue;
        }
        if driver.contains('=') {
            return None;
        }
        if driver.starts_with("hook.") {
            settings.push(format!("{driver}.enabled=false"));
        } else {
            settings.extend([
                format!("{driver}.clean="),
                format!("{driver}.smudge="),
                format!("{driver}.process="),
                format!("{driver}.required=false"),
            ]);
        }
    }
    Some(
        settings
            .into_iter()
            .flat_map(|s| ["-c".to_string(), s])
            .collect(),
    )
}

/// Whether the working tree has any staged or unstaged changes (incl. untracked).
/// Runs no program the repository's configuration names, as [`status`].
#[must_use]
pub fn is_dirty(dir: &Path) -> bool {
    !status(dir).is_empty()
}

/// The changed files reported by `git status --porcelain`, without running any
/// program the repository's configuration names: [`status_with`] for the whole
/// repository and [`Filters::Refuse`].
#[must_use]
pub fn status(dir: &Path) -> Vec<FileStatus> {
    status_with(dir, &PathScope::Repository, Filters::Refuse)
}

/// The changed files inside `scope`: `git status --porcelain`, the paths made
/// relative to `dir` (T650).
///
/// Git reads a file whose size and time do not settle it through the file's
/// filter. With [`Filters::Run`] (a trusted workspace) the filter runs. With
/// [`Filters::Refuse`] no program the configuration names does, at the cost of
/// one more git process (T1087): such a file reads as modified, and changes
/// inside a submodule are not looked for. Nothing is reported when a filter's
/// name cannot be switched off (one with `=` in it).
#[must_use]
pub fn status_with(dir: &Path, scope: &PathScope, filters: Filters) -> Vec<FileStatus> {
    let Some(guard) = Guard::new(dir, filters) else {
        return Vec::new();
    };
    // T933: a racily clean index (a fresh clone) is refreshed once, so this
    // and every later status stop re-hashing it.
    index_refresh::refresh_index_once(dir, &guard);
    let mut args = vec!["status", "--porcelain"];
    if filters == Filters::Refuse {
        // A submodule has a configuration of its own.
        args.push("--ignore-submodules=dirty");
    }
    let spec = scope.pathspec();
    if let Some(spec) = &spec {
        args.extend(["--", spec]);
    }
    let mut rows = guard
        .stdout(dir, &args)
        .map_or_default(|s| parse_status(&s));
    // Porcelain paths are always repository-root-relative; callers work
    // relative to `dir` (T650).
    if let Some(loc) = locate(dir).filter(|l| !l.prefix.is_empty()) {
        for row in &mut rows {
            row.path = relative_to_prefix(&loc.prefix, &row.path);
        }
    }
    rows
}

/// `git blame` for a single 1-based line of a repo-relative path, without
/// running any program the repository's configuration names:
/// [`blame_line_with`] and [`Filters::Refuse`].
#[must_use]
pub fn blame_line(
    dir: &Path,
    rel_path: &str,
    line: usize,
    contents: Option<&str>,
) -> Option<BlameLine> {
    blame_line_with(dir, rel_path, line, contents, Filters::Refuse)
}

/// `git blame` for a single 1-based line of a repo-relative path, parsed into a
/// [`BlameLine`]. `None` when not a repo, the path is untracked, or on error.
///
/// `contents` is the buffer's text when it has unsaved edits (T657): git then
/// blames that text (`--contents -`) instead of the copy on disk, so `line`
/// means the same line the user sees, and edited lines come back uncommitted.
///
/// With [`Filters::Refuse`] neither the file's filter nor its `textconv` runs,
/// and a partial clone fetches nothing (T1087).
#[must_use]
pub fn blame_line_with(
    dir: &Path,
    rel_path: &str,
    line: usize,
    contents: Option<&str>,
    filters: Filters,
) -> Option<BlameLine> {
    let spec = format!("{line},{line}");
    let (cwd, path) = repo_target(dir, rel_path);
    let guard = Guard::new(&cwd, filters)?;
    let mut args = vec!["blame", "--line-porcelain", "-L", &spec];
    if filters == Filters::Refuse {
        args.push("--no-textconv");
    }
    if contents.is_some() {
        args.extend(["--contents", "-"]);
    }
    args.extend(["--", &path]);
    let out = match contents {
        None => guard.stdout(&cwd, &args)?,
        Some(text) => feed(guard.command(&cwd, &args, &[]).ok()?, text.as_bytes()).ok()?,
    };
    parse_blame_porcelain(&out)
}

/// Run a git command feeding `input` on stdin; return its stdout on success.
pub(crate) fn git_stdin(dir: &Path, args: &[&str], input: &[u8]) -> Result<String, GitError> {
    feed(git_command(dir, args)?, input)
}

/// Run `command` feeding `input` on stdin; return its stdout on success.
fn feed(mut command: Command, input: &[u8]) -> Result<String, GitError> {
    use std::io::Write;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Git may exit before it has read its input (outside a repository, or
    // on a bad argument). Writing then fails with a broken pipe; that is not
    // the answer: wait for git and report its own failure. Any other write
    // error, or a broken pipe from a git that still claims success, is real.
    let written = child
        .stdin
        .take()
        .ok_or_else(|| GitError::Io(std::io::Error::other("no stdin")))?
        .write_all(input);
    let out = program::wait_capped(child)?;
    match written {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => return Err(GitError::Io(e)),
        Err(e) if out.status.success() => return Err(GitError::Io(e)),
        _ => {}
    }
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(GitError::from_output(&out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off(keys: &str) -> Option<Vec<String>> {
        switched_off(keys.replace('|', "\0").as_bytes())
            .map(|args| args.into_iter().filter(|a| a != "-c").collect())
    }

    #[test]
    fn every_filter_and_hook_is_switched_off_once() {
        assert_eq!(off(""), Some(vec!["core.hooksPath=/dev/null".to_string()]));
        assert_eq!(
            off("filter.My.App.clean|filter.My.App.process|hook.x.command|filter.clean|").unwrap(),
            [
                "core.hooksPath=/dev/null",
                "filter.My.App.clean=",
                "filter.My.App.smudge=",
                "filter.My.App.process=",
                "filter.My.App.required=false",
                "hook.x.enabled=false",
            ]
        );
    }

    #[test]
    fn a_name_that_cannot_be_switched_off_stops_everything() {
        assert_eq!(off("filter.a=b.clean|"), None);
        assert_eq!(switched_off(b"filter.\xFF.clean\0"), None);
    }
}
