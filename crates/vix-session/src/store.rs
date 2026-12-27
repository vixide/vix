//! Writing `session.toml`.

use std::path::Path;

use vix_fileops::keep_broken;

use crate::{Extras, Session, Stored};

impl Session {
    /// Persist sessions to an explicit file (the counterpart of
    /// [`Session::load_from`]); parent directories are created as needed.
    /// Narrowed to owner-only on Unix, same as [`Session::save`].
    ///
    /// A file that does not load as sessions is first kept in a copy beside it
    /// (T1096, `vix_fileops::keep_broken`).
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written or
    /// serialized, or that copy cannot be made.
    pub fn save_to(&self, path: &Path) -> Result<(), confy::ConfyError> {
        keep_broken(path, |text| toml::from_str::<Self>(text).is_ok())
            .map_err(confy::ConfyError::ReadConfigurationFileError)?;
        // The extra keys (T826, T936, T941) are kept from the file being
        // replaced.
        let extras = Extras::read(path);
        let stored = Stored {
            last_seen_version: extras.last_seen_version,
            session: self,
            bookmarks: extras.bookmarks,
            changelists: extras.changelists,
            grid_widths: extras.grid_widths,
            trusted_files: extras.trusted_files,
        };
        vix_fileops::config_store::store(path, &stored)?;
        vix_fileops::restrict_to_owner(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_does_not_load_is_kept_before_it_is_replaced() {
        let dir = std::env::temp_dir().join(format!("vix-session-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.toml");
        std::fs::write(&path, "workspaces = [\n").unwrap();
        Session::default().save_to(&path).unwrap();
        Session::default().save_to(&path).unwrap();
        let kept = std::fs::read_to_string(dir.join("session copy.toml")).unwrap();
        assert_eq!(kept, "workspaces = [\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }
}
