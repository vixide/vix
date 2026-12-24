//! Keeping a configuration file that does not parse before it is replaced.

use std::io;
use std::path::{Path, PathBuf};

use crate::{unique_copy_name_by, write_atomic_private};

/// Before `path` is replaced: when it exists and `parses` refuses its text
/// (or it is not UTF-8), keep it as it is in a copy beside it, named as
/// [`unique_copy_name`](crate::unique_copy_name) does and readable by its
/// owner only. Returns the copy, or `None` when there was nothing to keep. A
/// copy that already holds the same bytes is used again.
///
/// # Errors
/// The file exists and cannot be read, or the copy cannot be written: the
/// caller must then not replace the file.
pub fn keep_broken(path: &Path, parses: impl Fn(&str) -> bool) -> io::Result<Option<PathBuf>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if std::str::from_utf8(&bytes).is_ok_and(parses) {
        return Ok(None);
    }
    let same = |p: &Path| std::fs::read(p).is_ok_and(|b| b == bytes);
    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let copy = unique_copy_name_by(dir, path, |p| p.symlink_metadata().is_ok() && !same(p))
        .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
    if !same(&copy) {
        write_atomic_private(&copy, &bytes)?;
    }
    Ok(Some(copy))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let name = format!("vix-fileops-keep-{tag}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_or_good_file_gets_no_copy() {
        let d = dir("good");
        let path = d.join("config.toml");
        assert_eq!(keep_broken(&path, |_| false).unwrap(), None);
        std::fs::write(&path, "good").unwrap();
        assert_eq!(keep_broken(&path, |t| t == "good").unwrap(), None);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }

    #[test]
    fn a_broken_file_is_copied_once_and_a_different_one_beside_it() {
        let d = dir("broken");
        let path = d.join("config.toml");
        std::fs::write(&path, "bad").unwrap();
        let first = keep_broken(&path, |_| false).unwrap().unwrap();
        assert_eq!(first, d.join("config copy.toml"));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "bad");
        assert_eq!(keep_broken(&path, |_| false).unwrap(), Some(first.clone()));
        std::fs::write(&path, b"caf\xe9").unwrap();
        let second = keep_broken(&path, |_| true).unwrap().unwrap();
        assert_eq!(second, d.join("config copy 2.toml"));
        assert_eq!(std::fs::read(&second).unwrap(), b"caf\xe9");
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "bad");
    }

    #[cfg(unix)]
    #[test]
    fn the_copy_is_owner_only_and_an_unreadable_file_is_an_error() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = dir("mode");
        let path = d.join("config.toml");
        std::fs::write(&path, "bad").unwrap();
        let copy = keep_broken(&path, |_| false).unwrap().unwrap();
        let mode = std::fs::metadata(copy).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // A folder of that name cannot be read as a file.
        assert!(keep_broken(&d, |_| false).is_err());
    }
}
