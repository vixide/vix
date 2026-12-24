//! Writing the settings file, and the messages about it.

use super::App;
use crate::messages::Level;

impl App {
    /// Persist settings to [`App::settings_path`] when one is set, else to the
    /// user's config directory. Every in-app settings write goes through here so
    /// a run pointed at another config file never touches the user's. A file
    /// that did not load is first kept in a copy, which a warning names (T1096).
    pub(super) fn store_settings(&mut self) -> Result<(), confy::ConfyError> {
        // With a project layer in effect, only the user's own settings and
        // in-app changes reach the user file, never the project's (T627).
        let settings = self.user_settings();
        let Some(path) = self.settings_file_path() else {
            return settings.save();
        };
        if let Some(copy) = settings.save_keeping_broken(&path)? {
            let text = t!("msg.settings_broken_kept", path = copy.display()).to_string();
            self.messages.push(Level::Warn, text);
        }
        Ok(())
    }

    /// [`App::store_settings`], but push a warning message instead of
    /// returning the error — for sites where the in-memory change already
    /// took effect and should be kept regardless of whether it could be
    /// persisted (Run H, T545: several such sites used to discard the
    /// error entirely via `let _ = self.store_settings();`).
    pub(super) fn store_settings_or_warn(&mut self) {
        if let Err(e) = self.store_settings() {
            self.messages.push(
                Level::Warn,
                t!("msg.settings_save_failed", error = e).to_string(),
            );
        }
    }

    /// Report that [`vix_settings::Settings::try_load`] failed before this `App` existed, so
    /// `main` can hand off what it caught (Run H, T537). `App::new` already
    /// received `Settings::default()` in that case (the caller's own
    /// fallback) — this only queues the message explaining why, called once,
    /// right after construction, before the first frame.
    pub fn warn_settings_load_failed(&mut self, error: &str) {
        self.messages.push(
            Level::Warn,
            t!("msg.settings_load_failed", error = error).to_string(),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::app::cov4::*;

    /// A path under a regular file, so every write to it fails.
    fn unwritable(dir: &Path) -> PathBuf {
        std::fs::write(dir.join("blocker"), "x").unwrap();
        dir.join("blocker").join("child.toml")
    }

    /// T1096: starting with a broken `config.toml` and quitting used to leave
    /// the defaults in its place.
    #[test]
    fn a_settings_file_that_did_not_load_is_kept_and_named() {
        let dir = temp("settings-broken");
        let broken = "theme = \"light\ntab_width = 8\n";
        let path = dir.join("config.toml");
        std::fs::write(&path, broken).unwrap();
        let mut app = app_at(&dir).with_settings_path(&path);
        app.store_settings_or_warn();
        let copy = dir.join("config copy.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), broken);
        let m = app.messages.items.last().unwrap();
        assert_eq!(
            m.text,
            t!("msg.settings_broken_kept", path = copy.display()).to_string()
        );
        let before = app.messages.items.len();
        app.store_settings_or_warn();
        assert_eq!(app.messages.items.len(), before);
        assert!(!dir.join("config copy 2.toml").exists());
    }

    #[test]
    fn settings_are_stored_to_the_chosen_path_and_a_failed_store_warns() {
        let dir = temp("sess-settings");
        let path = dir.join("cfg").join("config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut app = app_at(&dir).with_settings_path(&path);
        app.store_settings().unwrap();
        assert!(path.is_file());
        let before = app.messages.items.len();
        app.store_settings_or_warn();
        assert_eq!(app.messages.items.len(), before, "success is silent");

        let mut bad = app_at(&dir).with_settings_path(unwritable(&dir));
        bad.store_settings_or_warn();
        let m = bad.messages.items.last().expect("a warning");
        assert!(matches!(m.level, Level::Warn));
        assert!(
            m.text.starts_with(
                t!("msg.settings_save_failed", error = "")
                    .to_string()
                    .trim_end()
            )
        );
    }

    #[test]
    fn a_settings_load_failure_is_queued_as_a_warning() {
        let dir = temp("sess-loadfail");
        let mut app = app_at(&dir);
        app.warn_settings_load_failed("bad toml at line 3");
        let m = app.messages.items.last().unwrap();
        assert!(matches!(m.level, Level::Warn));
        assert_eq!(
            m.text,
            t!("msg.settings_load_failed", error = "bad toml at line 3").to_string()
        );
    }
}
