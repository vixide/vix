//! Whose backup is whose (T1122): this run's claim on the files it writes,
//! which of a buffer's backup files it may replace or delete, and the deletion
//! itself, ordered after any write the worker still has.

use std::path::{Path, PathBuf};

use vix_undo_store::hot_exit::{BackupKey, BackupStore, BaseVersion, Origin};

use super::{OwnedKey, WorkerMsg};
use crate::app::App;
use crate::editor::{DiskStamp, Tab};

impl App {
    /// Whether `owner` is this run's own id.
    pub(super) fn is_my_backup_owner(&self, owner: &str) -> bool {
        self.hot_exit
            .owner
            .as_ref()
            .is_some_and(|o| o.id() == owner)
    }

    /// Whether another editor that is still running wrote the backup file at
    /// `path`: it is neither offered nor touched here (T1122).
    pub(super) fn backup_held_elsewhere(&self, store: &BackupStore, path: &Path) -> bool {
        store
            .origin_of(path)
            .owner
            .is_some_and(|o| !self.is_my_backup_owner(&o) && store.is_running(&o))
    }

    /// Whether this run may replace or delete the backup file at `path`:
    /// there is none, it is this run's, it names no owner (an older Vix
    /// wrote it), or it was offered here and its writer is gone.
    pub(super) fn may_take_backup(&self, store: &BackupStore, path: &Path) -> bool {
        store.origin_of(path).owner.is_none_or(|o| {
            self.is_my_backup_owner(&o)
                || (self.hot_exit.offered.contains(path) && !store.is_running(&o))
        })
    }

    /// The file this run writes `key`'s backup to: the usual one, unless
    /// text there is not this run's to replace; then one of its own.
    pub(super) fn backup_slot(
        &mut self,
        store: &BackupStore,
        key: BackupKey<'_>,
    ) -> (PathBuf, String) {
        let owner = self
            .hot_exit
            .owner
            .get_or_insert_with(|| store.claim())
            .id()
            .to_owned();
        let usual = store.path_of(key);
        let own = store.alternate_path_of(key, &owner);
        let keep_own =
            own != usual && (self.hot_exit.in_flight.contains_key(&own) || own.is_file());
        let slot = if !keep_own && self.may_take_backup(store, &usual) {
            usual
        } else {
            own
        };
        (slot, owner)
    }

    /// Delete the backup file at `path`: through the worker when it still
    /// has a request for it (cancelling that write and running after it), so
    /// a write in flight cannot bring a deleted backup back; else at once.
    pub(super) fn remove_backup_file(&mut self, store: &BackupStore, path: &Path) {
        self.drain_backup_results();
        if self.hot_exit.in_flight.contains_key(path)
            && let Some(requests) = self.backup_worker()
        {
            let (seq, _) = self.next_backup_request(path);
            let msg = WorkerMsg::Remove {
                store: store.clone(),
                path: path.to_path_buf(),
                seq,
            };
            if !self.send_to_backup_worker(&requests, msg) {
                // No worker left to race with: delete it here.
                store.remove_at(path);
            }
            return;
        }
        store.remove_at(path);
    }

    /// Delete every backup of `key` that is this run's to delete.
    pub(super) fn remove_backup(&mut self, store: &BackupStore, key: &OwnedKey) {
        self.drain_backup_results();
        let mut paths = store.paths_for(key.as_key());
        // A first write still on its way is not on disk yet.
        let own = self
            .hot_exit
            .owner
            .as_ref()
            .map(|o| store.alternate_path_of(key.as_key(), o.id()));
        for path in [Some(store.path_of(key.as_key())), own]
            .into_iter()
            .flatten()
        {
            if self.hot_exit.in_flight.contains_key(&path) && !paths.contains(&path) {
                paths.push(path);
            }
        }
        for path in paths {
            if self.hot_exit.in_flight.contains_key(&path) || self.may_take_backup(store, &path) {
                self.remove_backup_file(store, &path);
            }
        }
    }

    /// What `tab`'s backup records: this run, and the version of the file
    /// its text came from (T1122).
    pub(super) fn backup_origin(tab: &Tab, owner: String) -> Origin {
        let mut origin = Origin::default();
        origin.owner = Some(owner);
        if let DiskStamp::Seen(stat) = tab.base_version {
            origin.base = Some(BaseVersion::new(stat.len, stat.modified));
        }
        origin
    }
}
