//! **IM → Clear History**.

use super::ImDialog;
use crate::app::App;
use vix_im::ConversationId;

impl App {
    /// **IM → Clear History**: ask first.
    pub(super) fn im_ask_clear(&mut self) {
        let Some(id) = self.im.selected_id() else {
            return;
        };
        let title = self.im.title(&id);
        self.im_dialog = Some(ImDialog::Clear { id, title });
    }

    /// Wipe a conversation's messages and its history file.
    pub(super) fn im_clear(&mut self, id: &ConversationId) {
        // The file first: "cleared" is only said once it is gone.
        if let Some(path) = self.im.history_path(id)
            && let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            self.status = t!("msg.command_failed", error = e.to_string()).to_string();
            self.messages.error(self.status.clone());
            return;
        }
        if let Some(c) = self.im.inbox.get_mut(id) {
            c.clear();
        }
        let name = self.im.title(id);
        self.status = t!("status.im_history_cleared", name = name).to_string();
    }
}
