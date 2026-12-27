//! Writing the settings file.

use std::path::{Path, PathBuf};

use crate::Settings;

impl Settings {
    /// Persist settings to the user's config directory. `config.toml` can
    /// carry sensitive content (e.g. a custom `ai_command` template with an
    /// embedded API key), so a new file is created owner-only and on Unix an
    /// existing one is narrowed to owner-only after each save (T133). The
    /// write is atomic (T1126, `vix_fileops::config_store`): a crash or a
    /// full disk leaves the old file whole.
    ///
    /// # Errors
    ///
    /// Returns a [`confy::ConfyError`] if the config directory cannot be
    /// created or the file cannot be written/serialized.
    pub fn save(&self) -> Result<(), confy::ConfyError> {
        let path = Self::config_path().ok_or_else(|| {
            confy::ConfyError::BadConfigDirectory("no configuration directory".to_string())
        })?;
        self.save_to(&path)
    }

    /// Persist settings to an explicit file (the counterpart of
    /// [`Settings::load_from`]); parent directories are created as needed.
    /// Narrowed to owner-only on Unix, same as [`Settings::save`].
    ///
    /// # Errors
    ///
    /// Returns a [`confy::ConfyError`] if the file cannot be written or
    /// serialized.
    pub fn save_to(&self, path: &Path) -> Result<(), confy::ConfyError> {
        self.save_keeping_broken(path).map(|_| ())
    }

    /// [`Settings::save_to`], returning the copy it made of a file that did
    /// not load as settings (a typing error in a hand-edited file, say), so
    /// the caller can name it (T1096). `None`: there was nothing to keep.
    ///
    /// # Errors
    ///
    /// As [`Settings::save_to`], and when that copy cannot be made; the file
    /// is then left as it is.
    pub fn save_keeping_broken(&self, path: &Path) -> Result<Option<PathBuf>, confy::ConfyError> {
        let kept = vix_fileops::keep_broken(path, |text| toml::from_str::<Self>(text).is_ok())
            .map_err(confy::ConfyError::ReadConfigurationFileError)?;
        vix_fileops::config_store::store(path, self)?;
        vix_fileops::restrict_to_owner(path);
        Ok(kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T1126: a write that fails part-way leaves the old file as it was.
    #[test]
    fn a_failed_write_leaves_the_old_settings_readable() {
        use vix_fileops::fault::{SaveFault, inject};
        let dir = std::env::temp_dir().join(format!("vix-settings-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        Settings::default().save_to(&path).unwrap();
        let old = std::fs::read_to_string(&path).unwrap();

        let changed = Settings {
            theme: "other".to_string(),
            ..Settings::default()
        };
        for fault in [SaveFault::TempWrite, SaveFault::TempSync] {
            let _armed = inject(fault);
            assert!(changed.save_to(&path).is_err(), "{fault:?}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), old, "{fault:?}");
        }
        assert!(Settings::try_load_from(&path).is_ok());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no leftovers");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_that_does_not_load_is_kept_before_it_is_replaced() {
        let dir = std::env::temp_dir().join(format!("vix-settings-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let broken = "theme = \"light\"\ntab_width = = 8\n";
        std::fs::write(&path, broken).unwrap();
        assert!(Settings::try_load_from(&path).is_err());

        let settings = Settings::default();
        let kept = settings.save_keeping_broken(&path).unwrap().unwrap();
        assert_eq!(kept, dir.join("config copy.toml"));
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), broken);
        assert!(Settings::try_load_from(&path).is_ok());

        // A good file is replaced without a copy.
        assert_eq!(settings.save_keeping_broken(&path).unwrap(), None);
        settings.save_to(&path).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }
}
