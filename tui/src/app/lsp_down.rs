//! What the user is told when a language server is missing or gives up.

use super::{App, frame_error_text};
use vix_i18n::t;

impl App {
    /// Tell the user a language server is down for good: it crashed past
    /// its respawn budget, or its command is not really installed (a rustup
    /// proxy without its component), in which case the message says how to
    /// install it.
    pub(super) fn report_lsp_server_down(&mut self, event: &crate::lsp::LspEvent) {
        if let crate::lsp::LspEvent::ServerFromOtherToolchain {
            language_id,
            toolchain,
            install,
        } = event
        {
            let text = t!(
                "msg.lsp_server_other_toolchain",
                language = language_id,
                toolchain = toolchain,
                install = install
            );
            self.status = text.to_string();
            self.messages.info(text.to_string());
            return;
        }
        let text = match event {
            crate::lsp::LspEvent::ServerNotInstalled {
                language_id,
                install,
            } => t!(
                "msg.lsp_server_not_installed",
                language = language_id,
                install = install
            ),
            crate::lsp::LspEvent::ServerCrashed(language_id) => {
                t!("msg.lsp_server_crashed", language = language_id)
            }
            crate::lsp::LspEvent::ServerDropped { language_id, error } => t!(
                "msg.lsp_server_dropped",
                language = language_id,
                reason = frame_error_text(error)
            ),
            _ => return,
        };
        // Also on the status line: the Messages dock is narrow, and this is
        // the one message that says why hover, completion and diagnostics
        // never arrive (and, for a rustup proxy, how to fix it).
        self.status = text.to_string();
        self.messages.error(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::right_dock::Level;

    /// T1101: Rust help works, so this is news and not an error.
    #[test]
    fn a_server_from_another_toolchain_is_named_with_the_install_command() {
        let dir = crate::fileops::user_dirs::temp_dir();
        let mut a = App::new(dir, crate::settings::Settings::default());
        a.report_lsp_server_down(&crate::lsp::LspEvent::ServerFromOtherToolchain {
            language_id: "rust".to_string(),
            toolchain: "stable".to_string(),
            install: "rustup component add rust-analyzer".to_string(),
        });
        assert!(a.status.contains("stable") && a.status.contains("rustup component add"));
        let last = a.messages.items.last().unwrap();
        assert_eq!(last.text, a.status);
        assert!(matches!(last.level, Level::Info));
    }
}
