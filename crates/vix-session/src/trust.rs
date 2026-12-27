//! Workspace trust: the decision (T132), and the project files as they were
//! when it was made (T948).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Extras, MAX_WORKSPACES, Session, Stored, WorkspaceSession};

/// The top-level `session.toml` key holding, per workspace `root`, the
/// SHA-256 of each project file the user trusted (T948): an array of tables
/// beside the sessions. Read it with [`Session::trusted_files_from`], write it
/// with [`Session::record_trusted_files_to`]; every other write keeps it.
pub const TRUSTED_FILES_KEY: &str = "trusted_files";

/// One row of the [`TRUSTED_FILES_KEY`] array.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredTrustedFiles {
    /// The workspace key (`WorkspaceSession::root`) it belongs to.
    root: String,
    /// Path below the workspace root to lowercase SHA-256.
    files: BTreeMap<String, String>,
}

impl Session {
    /// Record `root`'s script-trust decision (T132) — `None` for "not yet
    /// asked", `Some(true)`/`Some(false)` for trusted/declined — creating a
    /// minimal entry if `root` has no saved session yet (the trust prompt
    /// can fire before the first real `set_workspace` save, e.g. a brand
    /// new workspace opened with a file argument). Deliberately **not**
    /// [`Self::set_workspace`]: that also bumps `visits` (this isn't an
    /// "open" event) and this narrow field-set shouldn't disturb anything
    /// else already saved for `root` (open files, project history, …).
    pub fn set_scripts_trusted(&mut self, root: &str, trusted: Option<bool>) {
        if let Some(ws) = self.workspaces.iter_mut().find(|w| w.root == root) {
            ws.scripts_trusted = trusted;
        } else {
            self.workspaces.insert(
                0,
                WorkspaceSession {
                    root: root.to_string(),
                    scripts_trusted: trusted,
                    ..Default::default()
                },
            );
            self.workspaces.truncate(MAX_WORKSPACES);
        }
    }

    /// The files trusted with the workspace `root` in the user's
    /// `session.toml` ([`TRUSTED_FILES_KEY`]), path to SHA-256. `None` when
    /// none were recorded, as for a workspace trusted before T948; an empty map
    /// says there were no such files. Never creates the file.
    #[must_use]
    pub fn trusted_files(root: &str) -> Option<BTreeMap<String, String>> {
        Self::trusted_files_from(&Self::user_file().ok()?, root)
    }

    /// [`Session::trusted_files`] for an explicit file.
    #[must_use]
    pub fn trusted_files_from(path: &Path, root: &str) -> Option<BTreeMap<String, String>> {
        let mut rows = Extras::read(path).trusted_files.into_iter();
        rows.find(|r| r.root == root).map(|r| r.files)
    }

    /// Replace the trusted files of the workspace `root` in the user's
    /// `session.toml`, leaving everything else.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_trusted_files(
        root: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<(), confy::ConfyError> {
        Self::record_trusted_files_to(&Self::user_file()?, root, files)
    }

    /// [`Session::record_trusted_files`] for an explicit file; the file is
    /// created when missing and narrowed to owner-only on Unix. The rows of
    /// workspaces the file no longer keeps a session for are dropped; `root`'s
    /// own is always kept.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_trusted_files_to(
        path: &Path,
        root: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<(), confy::ConfyError> {
        let session = Self::load_existing_from(path);
        let extras = Extras::read(path);
        let mut trusted_files: Vec<StoredTrustedFiles> = extras
            .trusted_files
            .into_iter()
            .filter(|r| r.root != root && session.workspace(&r.root).is_some())
            .collect();
        trusted_files.push(StoredTrustedFiles {
            root: root.to_string(),
            files: files.clone(),
        });
        let stored = Stored {
            last_seen_version: extras.last_seen_version,
            session: &session,
            bookmarks: extras.bookmarks,
            changelists: extras.changelists,
            grid_widths: extras.grid_widths,
            trusted_files,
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
    fn trusted_files_round_trip_per_workspace_and_survive_other_writes() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-session-trust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.toml");
        assert_eq!(Session::trusted_files_from(&path, "/ws"), None);
        assert!(!path.exists(), "reading creates nothing");

        let files = BTreeMap::from([(".vix/settings.toml".to_string(), "ab".to_string())]);
        Session::record_trusted_files_to(&path, "/ws", &files).unwrap();
        let widths = [crate::GridWidthsRecord::new("table:/t.csv", vec![3])];
        Session::record_grid_widths_to(&path, "/ws", &widths).unwrap();
        let mut session = Session::load_from(&path);
        session.set_scripts_trusted("/ws", Some(true));
        session.save_to(&path).unwrap();
        assert_eq!(
            Session::trusted_files_from(&path, "/ws"),
            Some(files),
            "kept by other writes"
        );

        // None at all is not the same as never recorded.
        Session::record_trusted_files_to(&path, "/bare", &BTreeMap::new()).unwrap();
        assert_eq!(
            Session::trusted_files_from(&path, "/bare"),
            Some(BTreeMap::new())
        );
        assert!(Session::trusted_files_from(&path, "/ws").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
