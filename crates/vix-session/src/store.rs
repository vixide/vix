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
        // The extra keys (T826, T936, T941) are kept from the file being
        // replaced.
        replace(path, self, Extras::read(path))
    }
}

/// Replace `path` with `session` and `extras`: the one write every
/// `Session` function that changes the file goes through. A file in which
/// either part does not load is first kept in a copy beside it (T1096, T1141),
/// since what did not load is about to be written over.
///
/// # Errors
/// Returns a [`confy::ConfyError`] if the file cannot be written or
/// serialized, or that copy cannot be made.
pub(crate) fn replace(
    path: &Path,
    session: &Session,
    extras: Extras,
) -> Result<(), confy::ConfyError> {
    keep_broken(path, |text| {
        toml::from_str::<Session>(text).is_ok() && toml::from_str::<Extras>(text).is_ok()
    })
    .map_err(confy::ConfyError::ReadConfigurationFileError)?;
    let stored = Stored {
        last_seen_version: extras.last_seen_version,
        session,
        bookmarks: extras.bookmarks,
        changelists: extras.changelists,
        grid_widths: extras.grid_widths,
        trusted_files: extras.trusted_files,
    };
    vix_fileops::config_store::store(path, &stored)?;
    vix_fileops::restrict_to_owner(path);
    Ok(())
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

    /// One writer of the file, by name.
    type Writer = (
        &'static str,
        fn(&Path) -> Result<(), confy::ConfyError>,
    );

    /// Every function that writes the file (audit of 2026-12-31, finding 6).
    const WRITERS: [Writer; 6] = [
        ("save_to", |p| Session::default().save_to(p)),
        ("seen version", |p| {
            Session::record_seen_version_to(p, "9.9.9")
        }),
        ("bookmarks", |p| Session::record_bookmarks_to(p, "/ws", &[])),
        ("changelists", |p| {
            Session::record_changelists_to(p, "/ws", &[])
        }),
        ("grid widths", |p| {
            Session::record_grid_widths_to(p, "/ws", &[])
        }),
        ("trusted files", |p| {
            Session::record_trusted_files_to(p, "/ws", &std::collections::BTreeMap::new())
        }),
    ];

    /// The writers that leave no `session copy.toml` of `text`.
    fn writers_that_lose(tag: &str, text: &str) -> Vec<&'static str> {
        let mut lost = Vec::new();
        for (name, write) in WRITERS {
            let dir = vix_fileops::user_dirs::temp_dir()
                .join(format!("vix-session-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("session.toml");
            std::fs::write(&path, text).unwrap();
            write(&path).unwrap();
            let kept = std::fs::read_to_string(dir.join("session copy.toml"));
            if kept.ok().as_deref() != Some(text) {
                lost.push(name);
            }
            std::fs::remove_dir_all(&dir).ok();
        }
        lost
    }

    #[test]
    fn every_writer_keeps_a_file_that_does_not_load() {
        assert_eq!(
            writers_that_lose("every", "workspaces = [\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_file_whose_extra_keys_do_not_load_is_kept_too() {
        // The sessions parse; the bookmarks have a wrong type.
        let text = "workspaces = []\nbookmarks = \"none\"\n";
        assert!(toml::from_str::<Session>(text).is_ok());
        assert_eq!(writers_that_lose("extras", text), Vec::<&str>::new());
    }
}
