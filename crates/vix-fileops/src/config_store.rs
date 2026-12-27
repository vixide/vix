//! Reading and writing Vix's TOML files in `confy`'s format, atomically
//! (T1126).
//!
//! `confy` truncates a file and then writes it, so a crash or a full disk in
//! between leaves it empty or cut short. Every settings, session and database
//! store goes through [`store`] instead: a temporary file, renamed over the
//! target ([`crate::write_atomic_private`]). This is the only module that
//! calls `confy`'s reading and writing functions
//! (`tui/tests/code_lints.rs`).

use std::io;
use std::path::Path;

use confy::ConfyError;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Load `path`, writing the default out when the file is missing (as
/// `confy::load_path` does, but atomically).
///
/// # Errors
///
/// A [`ConfyError`] when the file cannot be read or parsed, or the default
/// cannot be written.
///
/// # Examples
///
/// ```
/// let dir = vix_fileops::user_dirs::temp_dir();
/// let path = dir.join(format!("vix-config-store-doc-{}.toml", std::process::id()));
/// # let _ = std::fs::remove_file(&path);
/// let fresh: std::collections::BTreeMap<String, u32> =
///     vix_fileops::config_store::load(&path)?;
/// assert!(fresh.is_empty() && path.is_file());
/// # std::fs::remove_file(&path).ok();
/// # Ok::<(), confy::ConfyError>(())
/// ```
pub fn load<T: Serialize + DeserializeOwned + Default>(path: &Path) -> Result<T, ConfyError> {
    if std::fs::metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
        let value = T::default();
        store(path, &value)?;
        return Ok(value);
    }
    confy::load_path(path)
}

/// Replace `path` with `value` as TOML, creating the directory. The old file
/// is there, whole, until the new one is. An existing file keeps its
/// permissions (and a symlink stays a symlink); a new one is owner-only. A
/// read-only file is left alone, as when it was written in place.
///
/// # Errors
///
/// A [`ConfyError`] when the value cannot be serialized or the file cannot be
/// written; the old file is then unchanged.
pub fn store<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfyError> {
    let text = toml::to_string_pretty(value)
        .map_err(|e| ConfyError::WriteConfigurationFileError(io::Error::other(e)))?;
    let dir = path.parent().ok_or_else(|| {
        ConfyError::BadConfigDirectory(format!("{} is a root or prefix", path.display()))
    })?;
    std::fs::create_dir_all(dir).map_err(ConfyError::DirectoryCreationFailed)?;
    // A rename would replace a file its owner marked read-only.
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(ConfyError::OpenConfigurationFileError(
            io::ErrorKind::PermissionDenied.into(),
        ));
    }
    crate::write_atomic_private(path, text.as_bytes())
        .map_err(ConfyError::WriteConfigurationFileError)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn dir(tag: &str) -> std::path::PathBuf {
        let dir = crate::user_dirs::temp_dir()
            .join(format!("vix-config-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn table(n: u32) -> BTreeMap<String, u32> {
        BTreeMap::from([("n".to_string(), n)])
    }

    #[test]
    fn a_store_round_trips_and_creates_the_directory() {
        let dir = dir("round");
        let path = dir.join("deep").join("a.toml");
        store(&path, &table(1)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "n = 1\n");
        assert_eq!(load::<BTreeMap<String, u32>>(&path).unwrap(), table(1));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn permissions_and_symlinks_are_kept() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = dir("modes");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let set = |p: &Path, m: u32| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        };
        let path = dir.join("a.toml");
        store(&path, &table(1)).unwrap();
        assert_eq!(mode(&path), 0o600, "a new file is owner-only");
        set(&path, 0o640);
        store(&path, &table(2)).unwrap();
        assert_eq!(mode(&path), 0o640);

        let link = dir.join("link.toml");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        store(&link, &table(3)).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(load::<BTreeMap<String, u32>>(&path).unwrap(), table(3));

        set(&path, 0o400);
        assert!(store(&path, &table(4)).is_err(), "read-only is left alone");
        assert_eq!(load::<BTreeMap<String, u32>>(&path).unwrap(), table(3));
        set(&path, 0o600);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(feature = "fault-injection")]
    #[test]
    fn a_failed_write_leaves_the_old_file() {
        use crate::fault::{SaveFault, inject};
        let dir = dir("fault");
        let path = dir.join("a.toml");
        store(&path, &table(1)).unwrap();
        let _armed = inject(SaveFault::TempWrite);
        assert!(store(&path, &table(2)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "n = 1\n");
        std::fs::remove_dir_all(&dir).ok();
    }
}
