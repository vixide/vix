//! Column widths set by hand in a grid (T1034), kept beside the sessions
//! like the bookmarks: a reload of the same file or query, in this run or
//! a later one, draws its columns as they were left.

use serde::{Deserialize, Serialize};

use crate::{Extras, Session, Stored};

/// The top-level `session.toml` key holding the column widths set by hand
/// in the grids (T1034), an array of tables with the workspace `root`
/// beside each [`GridWidthsRecord`]'s fields. Read it with
/// [`Session::grid_widths_from`], write it with
/// [`Session::record_grid_widths_to`]; every other write keeps it.
pub const GRID_WIDTHS_KEY: &str = "grid_widths";

/// The widths one grid was given by hand: its key (the host's name for
/// the file or query it shows) and one entry per column, `0` for a
/// column left to measure itself. What an entry means is the host's.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridWidthsRecord {
    /// The grid's key, such as `table:/path/to/file.csv`.
    pub key: String,
    /// One width per column.
    pub widths: Vec<i64>,
}

impl GridWidthsRecord {
    /// The widths `widths` of the grid `key`.
    #[must_use]
    pub fn new(key: impl Into<String>, widths: Vec<i64>) -> Self {
        GridWidthsRecord {
            key: key.into(),
            widths,
        }
    }
}

/// One row of the [`GRID_WIDTHS_KEY`] array: a grid's widths and its
/// workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredGridWidths {
    /// The workspace key (`WorkspaceSession::root`) it belongs to.
    root: String,
    /// See [`GridWidthsRecord::key`].
    key: String,
    /// See [`GridWidthsRecord::widths`].
    widths: Vec<i64>,
}

impl Session {
    /// The grid widths saved for the workspace `root` in the user's
    /// `session.toml` ([`GRID_WIDTHS_KEY`]); none when the file or the key
    /// is missing. Never creates the file.
    #[must_use]
    pub fn grid_widths(root: &str) -> Vec<GridWidthsRecord> {
        Self::user_file()
            .ok()
            .map_or_default(|path| Self::grid_widths_from(&path, root))
    }

    /// [`Session::grid_widths`] for an explicit file.
    #[must_use]
    pub fn grid_widths_from(path: &std::path::Path, root: &str) -> Vec<GridWidthsRecord> {
        Extras::read(path)
            .grid_widths
            .into_iter()
            .filter(|g| g.root == root)
            .map(|g| GridWidthsRecord::new(g.key, g.widths))
            .collect()
    }

    /// Replace the grid widths saved for the workspace `root` in the
    /// user's `session.toml` with `records`, leaving everything else.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_grid_widths(
        root: &str,
        records: &[GridWidthsRecord],
    ) -> Result<(), confy::ConfyError> {
        Self::record_grid_widths_to(&Self::user_file()?, root, records)
    }

    /// [`Session::record_grid_widths`] for an explicit file; the file is
    /// created when missing and narrowed to owner-only on Unix. As with the
    /// bookmarks, the widths of a workspace the file no longer keeps a
    /// session for are dropped; `root`'s own are always kept.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_grid_widths_to(
        path: &std::path::Path,
        root: &str,
        records: &[GridWidthsRecord],
    ) -> Result<(), confy::ConfyError> {
        let session = Self::load_existing_from(path);
        let extras = Extras::read(path);
        let mut grid_widths: Vec<StoredGridWidths> = extras
            .grid_widths
            .into_iter()
            .filter(|g| g.root != root && session.workspace(&g.root).is_some())
            .collect();
        grid_widths.extend(records.iter().map(|r| StoredGridWidths {
            root: root.to_string(),
            key: r.key.clone(),
            widths: r.widths.clone(),
        }));
        let stored = Stored {
            last_seen_version: extras.last_seen_version,
            session: &session,
            bookmarks: extras.bookmarks,
            changelists: extras.changelists,
            grid_widths,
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
    fn grid_widths_round_trip_per_workspace_beside_the_bookmarks() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-session-grid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.toml");
        let records = vec![GridWidthsRecord::new("table:/t.csv", vec![0, 12])];
        Session::record_grid_widths_to(&path, "/ws", &records).unwrap();
        let marks = [crate::BookmarkRecord::new("a.rs", 3, 1, None)];
        Session::record_bookmarks_to(&path, "/ws", &marks).unwrap();
        assert_eq!(Session::grid_widths_from(&path, "/ws"), records, "kept");
        assert_eq!(Session::grid_widths_from(&path, "/other"), Vec::new());
        Session::default().save_to(&path).unwrap();
        assert_eq!(
            Session::grid_widths_from(&path, "/ws"),
            records,
            "a save keeps them"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
