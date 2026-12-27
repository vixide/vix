//! Putting a backup's text back: into the tab of the file it came from, or as
//! an unsaved untitled buffer. Either way the backup becomes this run's
//! (T1122).

use std::path::Path;

use vix_undo_store::hot_exit::{BackupKey, BaseVersion};

use super::Recovery;
use crate::app::{App, DiffViewState};
use crate::editor::{DiskStamp, Tab};
use crate::geo::Geo;

impl App {
    /// Show the file as opened against its backup in the diff overlay.
    pub(super) fn show_backup_diff(&mut self, path: &Path, slot: &Path) {
        let Some(store) = self.backup_store() else {
            return;
        };
        self.settle_backup(slot);
        let Some((backup, _)) = store.read_at(slot) else {
            return;
        };
        let Some(current) = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(path))
            .map(Tab::text)
        else {
            return;
        };
        let lines = crate::diff_view::build(&current, &backup.text);
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.diff_view = Some(DiffViewState {
            title: t!("ui.hot_exit_diff", name = name).to_string(),
            lines,
            scroll: 0,
        });
    }

    /// Put the backup file `slot` back into `path`'s tab. The backup becomes
    /// this run's: rewritten under its own name, so another editor leaves it
    /// alone. Any other backup of the file waits for the next open.
    pub(super) fn recover_file(
        &mut self,
        path: &Path,
        identity: &str,
        slot: &Path,
        base: Option<BaseVersion>,
    ) {
        let Some(store) = self.backup_store() else {
            return;
        };
        self.settle_backup(slot);
        // Another editor may have recovered it since it was offered.
        if self.backup_held_elsewhere(&store, slot) {
            return;
        }
        let Some((backup, _)) = store.read_at(slot) else {
            return;
        };
        let Some((i, tab)) = self
            .editor
            .tabs
            .iter_mut()
            .enumerate()
            .find(|(_, t)| t.path.as_deref() == Some(path))
        else {
            return;
        };
        let caret = tab.editor.get_cursor().min(backup.text.chars().count());
        tab.editor.set_content(&backup.text);
        tab.editor.set_selection(None);
        tab.editor.set_cursor(caret);
        tab.dirty = true;
        tab.preview = false;
        // The text still comes from the version it was typed on.
        if let (Some(base), DiskStamp::Seen(mut stat)) = (base, tab.base_version) {
            stat.len = base.len;
            stat.modified = base.modified;
            tab.base_version = DiskStamp::Seen(stat);
        }
        tab.backup.revision = None;
        tab.backup.written_at = None;
        self.editor.active = i;
        self.hot_exit.pending.retain(
            |item| !matches!(item, Recovery::File { identity: other, .. } if other == identity),
        );
        self.backup_dirty_tabs(false);
        let (now, _) = self.backup_slot(&store, BackupKey::File(identity));
        if now != slot
            && !self.hot_exit.in_flight.contains_key(&now)
            && now.is_file()
            && self.may_take_backup(&store, slot)
        {
            self.remove_backup_file(&store, slot);
        }
        self.status = t!("status.hot_exit_recovered").to_string();
    }

    /// Reopen untitled backups as unsaved buffers, and take them over.
    pub(super) fn recover_untitled(&mut self, ids: Vec<String>) {
        let Some(store) = self.backup_store() else {
            return;
        };
        let workspace = self.session_key();
        let mut count = 0usize;
        for id in ids {
            let key = BackupKey::Untitled {
                workspace: &workspace,
                id: &id,
            };
            let slot = store.path_of(key);
            self.settle_backup(&slot);
            if self.backup_held_elsewhere(&store, &slot) {
                continue;
            }
            let Some(backup) = store.read(key) else {
                continue;
            };
            self.editor.new_tab_with_content(&backup.text);
            if let Some(tab) = self.editor.active_tab_mut() {
                // Restored text is unsaved: the backup is rewritten as ours.
                tab.dirty = true;
                tab.backup.session_id = Some(id);
            }
            count = count.plus(1);
        }
        self.backup_dirty_tabs(false);
        self.status = t!("status.hot_exit_recovered_untitled", count = count).to_string();
    }
}
