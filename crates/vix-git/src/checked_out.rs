//! A stored version of a file as a checkout would write it (T1082).
//!
//! Git keeps a file's *clean* form and turns it into the working file on
//! checkout: line ends (`core.autocrlf`, `eol`), `working-tree-encoding` and
//! the smudge command of a `filter=` attribute (git-crypt, Git LFS). The
//! buffer holds that second form, so only that form can be compared with it,
//! or be spliced and staged again through the clean side.

use std::path::Path;

use crate::{
    GitError, NO_LAZY_FETCH, git, git_command_env, git_output, git_stdin, git_stdout, repo_target,
};

/// Which stored version of a file [`checked_out_blob`] reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum BlobAt<'a> {
    /// The last commit.
    Head,
    /// The staged version.
    Index,
    /// A conflict stage of an unresolved merge: 1 the common ancestor, 2
    /// yours, 3 theirs.
    Stage(u8),
    /// The tip of a branch, or any revision git understands.
    Rev(&'a str),
}

impl BlobAt<'_> {
    /// Git's name for this version of the repository-relative `path`, or
    /// `None` for a revision that would act as a git option.
    fn object_name(self, path: &str) -> Option<String> {
        match self {
            Self::Head => Some(format!("HEAD:{path}")),
            Self::Index => Some(format!(":{path}")),
            Self::Stage(n) => Some(format!(":{n}:{path}")),
            Self::Rev(rev) => (!rev.starts_with('-')).then(|| format!("{rev}:{path}")),
        }
    }
}

/// Whether git may run the programs its configuration names, a filter above
/// all ([`checked_out_blob`], [`crate::status_with`],
/// [`crate::blame_line_with`]): a copied repository brings its own along.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filters {
    /// Run it (a trusted workspace).
    Run,
    /// Never run one, nor fetch a partial clone's missing object: a file that
    /// has a filter is [`CheckedOut::Blocked`].
    Refuse,
}

/// Why a file with a filter has no checked-out text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum FilterBlock {
    /// The filter was not run: [`Filters::Refuse`].
    NotAllowed,
    /// The filter's command is missing or failed.
    Failed,
    /// The file is in Git LFS and its content is not on this machine; Vix
    /// does not download it.
    NotDownloaded,
}

/// What [`checked_out_blob`] found.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum CheckedOut {
    /// The bytes a checkout would write.
    Bytes(Vec<u8>),
    /// That version does not have the file.
    Missing,
    /// The file goes through a filter that gave no text, so there is nothing
    /// to compare with and nothing safe to stage.
    Blocked {
        /// The filter's name (`git-crypt`, `lfs`).
        filter: String,
        /// Why.
        why: FilterBlock,
    },
}

/// A configured `filter.<name>` driver.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Driver {
    name: String,
    /// It has a command for checkout (`smudge` or `process`), not only for
    /// staging (`clean`).
    smudges: bool,
}

/// The value of the `filter` attribute in `git check-attr -z -a` output.
/// `-a` lists only attributes that are given, so a driver that is really
/// called `unspecified` is not mistaken for no filter at all.
fn filter_attribute(output: &[u8]) -> Option<String> {
    let fields: Vec<&[u8]> = output.split(|&b| b == 0).collect();
    fields.as_chunks::<3>().0.iter().find_map(|f| match f {
        [_, b"filter", value] => Some(String::from_utf8_lossy(value).into_owned()),
        _ => None,
    })
}

/// The driver `name` in `git config -z --get-regexp ^filter\.` output, or
/// `None` when it has no command to run. As git reads it: the last value of a
/// key wins, a `process` replaces `smudge` and `clean` even when it is empty,
/// and an empty command is no command.
fn driver_named(config: &[u8], name: &str) -> Option<Driver> {
    let (mut smudge, mut clean, mut process) = (false, false, None);
    for entry in config.split(|&b| b == 0) {
        let entry = String::from_utf8_lossy(entry);
        let (key, value) = entry.split_once('\n').unwrap_or((entry.as_ref(), ""));
        let Some((driver, variable)) = key
            .strip_prefix("filter.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        if driver != name {
            continue;
        }
        let command = !value.is_empty();
        match variable {
            "smudge" => smudge = command,
            "clean" => clean = command,
            "process" => process = Some(command),
            _ => {}
        }
    }
    let smudges = process.unwrap_or(smudge);
    (smudges || process.unwrap_or(clean)).then(|| Driver {
        name: name.to_string(),
        smudges,
    })
}

/// Whether `bytes` are a Git LFS pointer rather than the file it stands for.
fn is_lfs_pointer(bytes: &[u8]) -> bool {
    bytes.starts_with(b"version https://git-lfs.github.com/spec/")
}

/// The driver that repository-relative `path` goes through, if any.
///
/// # Errors
///
/// Git could not say.
fn driver_of(cwd: &Path, path: &str) -> Result<Option<Driver>, GitError> {
    // It may read `.gitattributes` from the index, which a partial clone
    // would fetch.
    let args = ["check-attr", "-z", "-a", "--", path];
    let attrs = git_output(git_command_env(cwd, &args, &[NO_LAZY_FETCH])?)?;
    if !attrs.status.success() {
        return Err(GitError::from_output(&attrs));
    }
    let Some(name) = filter_attribute(&attrs.stdout) else {
        return Ok(None);
    };
    let config = git(cwd, &["config", "-z", "--get-regexp", r"^filter\."])?;
    match config.status.code() {
        Some(0) => Ok(driver_named(&config.stdout, &name)),
        Some(1) => Ok(None), // no filter is configured at all
        _ => Err(GitError::from_output(&config)),
    }
}

/// `git cat-file --filters`: `object` converted as a checkout converts it.
/// With `required`, a failure of that filter is git's failure too; otherwise
/// git prints the stored bytes and succeeds. Git LFS is told not to download.
fn convert(
    cwd: &Path,
    object: &str,
    required: Option<&str>,
    filters: Filters,
) -> std::io::Result<std::process::Output> {
    let setting = required.map(|name| format!("filter.{name}.required=true"));
    let mut args = Vec::new();
    if let Some(s) = setting.as_deref() {
        args.extend(["-c", s]);
    }
    args.extend(["cat-file", "--filters", object]);
    let mut env = vec![("GIT_LFS_SKIP_SMUDGE", "1")];
    if filters == Filters::Refuse {
        env.push(NO_LAZY_FETCH);
    }
    git_output(git_command_env(cwd, &args, &env)?)
}

/// The version `at` of `rel_path` (relative to `dir`) as a checkout would
/// write it: line ends, `working-tree-encoding` and any `filter=` applied
/// (T1082). [`crate::head_blob`], [`crate::index_blob`] and
/// [`crate::rev_blob`] give the stored form instead.
///
/// One git process for a file with no filter; one more with
/// [`Filters::Refuse`], which looks for a filter first, and for a file that
/// version does not have.
#[must_use]
pub fn checked_out_blob(
    dir: &Path,
    rel_path: &str,
    at: BlobAt<'_>,
    filters: Filters,
) -> CheckedOut {
    let (cwd, path) = repo_target(dir, rel_path);
    let Some(object) = at.object_name(&path) else {
        return CheckedOut::Missing;
    };
    if filters == Filters::Refuse {
        // Before anything else, a missing file included: staging one would
        // run the filter's clean side.
        match driver_of(&cwd, &path) {
            Ok(None) => {}
            Ok(Some(driver)) => {
                return CheckedOut::Blocked {
                    filter: driver.name,
                    why: FilterBlock::NotAllowed,
                };
            }
            Err(_) => return CheckedOut::Missing,
        }
    }
    let Ok(out) = convert(&cwd, &object, None, filters) else {
        return CheckedOut::Missing;
    };
    let ok = out.status.success();
    let pointer = is_lfs_pointer(&out.stdout);
    if ok && out.stderr.is_empty() && !pointer {
        return CheckedOut::Bytes(out.stdout);
    }
    // Something was said on stderr, or this is a pointer: find out whether a
    // filter let the file down, which git by itself only reports in words.
    let Some(driver) = driver_of(&cwd, &path).ok().flatten().filter(|d| d.smudges) else {
        return if ok {
            CheckedOut::Bytes(out.stdout)
        } else {
            CheckedOut::Missing
        };
    };
    let blocked = |why| CheckedOut::Blocked {
        filter: driver.name.clone(),
        why,
    };
    if ok && pointer {
        return blocked(FilterBlock::NotDownloaded);
    }
    if !ok {
        let exists = git(&cwd, &["cat-file", "-e", &object]).is_ok_and(|o| o.status.success());
        return if exists {
            blocked(FilterBlock::Failed)
        } else {
            CheckedOut::Missing
        };
    }
    // A name with `=` cannot be given to `-c`; it stays a failure.
    match convert(&cwd, &object, Some(&driver.name), filters) {
        Ok(strict) if strict.status.success() && !driver.name.contains('=') => {
            CheckedOut::Bytes(strict.stdout)
        }
        _ => blocked(FilterBlock::Failed),
    }
}

/// Whether the stored form of `rel_path` at `at` has no CRLF line end. When
/// the checked-out form has them, git converts this file's line ends, so a
/// working file with plain LF is not a change (`core.autocrlf=true`).
#[must_use]
pub fn stored_without_crlf(dir: &Path, rel_path: &str, at: BlobAt<'_>) -> bool {
    let (cwd, path) = repo_target(dir, rel_path);
    at.object_name(&path)
        .and_then(|object| git(&cwd, &["cat-file", "blob", &object]).ok())
        .is_some_and(|o| o.status.success() && !o.stdout.windows(2).any(|w| w == b"\r\n"))
}

/// Replace the index entry of `rel_path` with `content`, **as it would stand
/// in the working tree** (what [`checked_out_blob`] gives, in the file's own
/// encoding): git runs the clean side on it, as `git add` does. Giving this
/// the stored form of a file with a filter cleans it twice (T1082). The
/// working tree is not touched.
///
/// It runs the file's filter, so call it only where [`Filters::Run`] is
/// right or [`checked_out_blob`] found none.
///
/// # Errors
/// Git's own error when it refuses.
pub fn stage_bytes(dir: &Path, rel_path: &str, content: &[u8]) -> Result<(), GitError> {
    // T650: `--cacheinfo` takes a repository-root-relative path whatever the
    // cwd, so run from the top level with the root-relative path throughout.
    let (cwd, path) = repo_target(dir, rel_path);
    let hash = git_stdin(
        &cwd,
        &["hash-object", "-w", "--path", &path, "--stdin"],
        content,
    )?;
    let sha = hash.trim();
    // Preserve the file's existing index mode when known; default to a regular
    // non-executable file.
    let mode = git_stdout(&cwd, &["ls-files", "-s", "--", &path])
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "100644".to_string());
    let info = format!("{mode},{sha},{path}");
    let out = git(&cwd, &["update-index", "--add", "--cacheinfo", &info])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::from_output(&out))
    }
}

/// [`stage_bytes`] for UTF-8 text: `content` is the file as it would stand in
/// the working tree, not its stored form.
///
/// # Errors
/// Returns an error when the git plumbing commands fail.
pub fn stage_content(dir: &Path, rel_path: &str, content: &str) -> Result<(), GitError> {
    stage_bytes(dir, rel_path, content.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_attribute_is_read_whatever_it_is_called() {
        let z = |s: &str| s.replace('|', "\0").into_bytes();
        assert_eq!(filter_attribute(b""), None);
        assert_eq!(filter_attribute(&z("a|text|set|")), None);
        assert_eq!(
            filter_attribute(&z("a|text|set|a|filter|git-crypt|a|diff|git-crypt|")).as_deref(),
            Some("git-crypt")
        );
        // `-a` leaves an attribute out when it is unspecified, so this one is
        // a driver with a misleading name.
        assert_eq!(
            filter_attribute(&z("a|filter|unspecified|")).as_deref(),
            Some("unspecified")
        );
        // A file called `filter` is not an attribute.
        assert_eq!(filter_attribute(&z("filter|text|set|")), None);
    }

    #[test]
    fn a_driver_counts_only_with_a_command() {
        let cfg = |s: &str| s.replace('|', "\0").into_bytes();
        let smudges = |c: &str, n: &str| driver_named(&cfg(c), n).map(|d| d.smudges);
        let all = "filter.lfs.clean\ngit-lfs clean|filter.lfs.process\ngit-lfs p|\
                   filter.strip.clean\nstrip|filter.a.b.smudge\ncat|\
                   filter.off.smudge\n|filter.off.required\ntrue|filter.bare.required|";
        assert_eq!(smudges(all, "lfs"), Some(true));
        assert_eq!(smudges(all, "strip"), Some(false), "clean side only");
        assert_eq!(smudges(all, "a.b"), Some(true), "a dot in the name");
        assert_eq!(smudges(all, "off"), None, "an empty command");
        assert_eq!(smudges(all, "bare"), None);
        assert_eq!(smudges(all, "LFS"), None, "names are case-sensitive");
        assert_eq!(smudges("", "lfs"), None);
        let turned_off = "filter.lfs.smudge\ns|filter.lfs.process\np|filter.lfs.process\n|";
        assert_eq!(smudges(turned_off, "lfs"), None, "the last value wins");
    }

    #[test]
    fn a_revision_is_never_an_option() {
        assert_eq!(BlobAt::Rev("-x").object_name("f"), None);
        assert_eq!(BlobAt::Rev("v1").object_name("f").as_deref(), Some("v1:f"));
        assert_eq!(BlobAt::Head.object_name("f").as_deref(), Some("HEAD:f"));
        assert_eq!(BlobAt::Index.object_name("f").as_deref(), Some(":f"));
        assert_eq!(BlobAt::Stage(2).object_name("f").as_deref(), Some(":2:f"));
    }
}
