//! Adding folders to the workspace (**Workspace → Add Folder…**, and a
//! folder `vix` forwards from a Vix terminal, T1048).

use super::App;

impl App {
    /// Add a folder to the current workspace so the finder/search span it too,
    /// and tell every running LSP server that asked to hear about
    /// workspace-folder changes (T123f) — a server that only just now spawns
    /// gets the full, current folder list from its own `initialize` instead,
    /// so it needs no separate notification.
    pub(super) fn workspace_add_folder(&mut self, path: &str) {
        let folder = self.resolve(path.trim());
        if !crate::authority::current().is_dir(&folder) {
            self.status = t!("status.workspace_not_a_folder").to_string();
            return;
        }
        if !self.workspace_folders.contains(&folder) {
            self.workspace_folders.push(folder.clone());
            self.lsp.add_workspace_folder(&folder);
            self.build_file_index();
        }
        self.status = t!("status.workspace_folder_added", path = folder.display()).to_string();
    }
}
