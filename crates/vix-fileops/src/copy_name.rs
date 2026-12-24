//! A free name for a copy of a file beside the file itself.

use std::path::{Path, PathBuf};

mod keep_broken;
pub use keep_broken::keep_broken;

/// A name in `dir` derived from `original` that doesn't yet exist, appending
/// " copy", " copy 2", … before the extension. Used for same-directory copies.
///
/// Returns `None` only if every one of the four billion numbered names is
/// taken: no existing name is ever handed back.
#[must_use]
pub fn unique_copy_name(dir: &Path, original: &Path) -> Option<PathBuf> {
    // `symlink_metadata`, so a dangling link counts as taken.
    unique_copy_name_by(dir, original, |p| p.symlink_metadata().is_ok())
}

/// [`unique_copy_name`] where `taken` says which names exist: for a folder
/// that is not on this machine.
#[must_use]
pub fn unique_copy_name_by(
    dir: &Path,
    original: &Path,
    taken: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let stem = original
        .file_stem()
        .map_or_default(|s| s.to_string_lossy().into_owned());
    let ext = original
        .extension()
        .map(|e| e.to_string_lossy().into_owned());

    let named = |suffix: &str| match &ext {
        Some(e) => dir.join(format!("{stem}{suffix}.{e}")),
        None => dir.join(format!("{stem}{suffix}")),
    };
    // " copy", " copy 2", " copy 3", ...: the first that is free.
    (1_u32..=u32::MAX)
        .map(|n| {
            if n == 1 {
                named(" copy")
            } else {
                named(&format!(" copy {n}"))
            }
        })
        .find(|candidate| !taken(candidate))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    /// Copying onto a dangling link would write wherever it points.
    #[test]
    fn a_dangling_link_is_not_a_free_copy_name() {
        let dir =
            std::env::temp_dir().join(format!("vix-fileops-copy-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("a.txt");
        fs::write(&original, b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("a copy.txt")).unwrap();
        assert_eq!(
            unique_copy_name(&dir, &original),
            Some(dir.join("a copy 2.txt"))
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
