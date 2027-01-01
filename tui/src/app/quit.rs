//! Quitting: each unsaved tab is asked about first, then, once, an agent that
//! is still working (T1083). See `spec/ai-agents/index.md`, "Quitting while an
//! agent works".

use super::{App, AppFlags, Confirm, ConfirmKind, UnsavedMode, UnsavedPrompt};
use vix_input::{KeyCode, KeyEvent};

/// What follows closing the DB workbench: nothing, or the quit that is waiting
/// for its question to be answered (T1165).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AfterDb {
    /// Nothing is waiting.
    #[default]
    Stay,
    /// Quit once the workbench has closed.
    Quit,
}

impl AfterDb {
    /// [`Self::Quit`] when a quit is waiting for the workbench to close.
    pub(super) fn quit_waiting(waiting: bool) -> Self {
        if waiting { Self::Quit } else { Self::Stay }
    }
}

impl App {
    /// Quit, asking first about each tab that has unsaved changes and then
    /// about an agent that is working. Asked again while the agent question is
    /// open, it quits.
    pub(super) fn request_quit(&mut self) {
        if self.quit_question_open() {
            self.quit_now();
            return;
        }
        // Closing the database connection would lose staged changes or an open
        // transaction: the workbench asks first (T1165).
        if self.db_holds_quit() {
            return;
        }
        self.forget_unsaved_walk();
        self.note_deleted_files();
        if let Some(idx) = self.first_dirty_tab() {
            self.editor.active = idx;
            self.unsaved = Some(UnsavedPrompt {
                mode: UnsavedMode::Quit,
                name: self.active_tab_name(),
            });
        } else if !self.ask_about_agents() {
            self.flags.insert(AppFlags::SHOULD_QUIT);
        }
    }

    /// After a dirty tab is resolved during the walk, move on to the next one
    /// (or, when none remain, quit or do what the walk was for). The discarded
    /// text is dropped only when Vix does quit, so cancelling the question
    /// about an agent keeps it.
    pub(super) fn advance_quit(&mut self) {
        if let Some(idx) = self.first_dirty_tab() {
            self.editor.active = idx;
            let name = self.active_tab_name();
            if let Some(u) = self.unsaved.as_mut() {
                u.name = name;
            }
        } else {
            self.unsaved = None;
            let then = self.after_unsaved.take();
            if then.is_some() || !self.ask_about_agents() {
                self.finish_unsaved_walk(then);
            }
        }
    }

    /// Whether the question about a working agent is open: the
    /// `QuitQuestion` overlay, drawn over the others because the agent's own
    /// panel may be what is in front.
    pub(super) fn quit_question_open(&self) -> bool {
        self.confirm.as_ref().map(|c| c.kind) == Some(ConfirmKind::QuitWhileAgentWorks)
    }

    /// The agents with a turn running, or waiting for an answer to a
    /// permission request. An idle one is not in the list.
    #[cfg(feature = "ai")]
    fn working_agents(&self) -> Vec<String> {
        let native: Option<String>;
        #[cfg(feature = "ai-agents")]
        {
            native = self
                .native_panel
                .as_ref()
                .filter(|n| n.panel.busy)
                .map(|n| n.conversation.transcript.provider.name().to_string());
        }
        #[cfg(not(feature = "ai-agents"))]
        {
            native = None;
        }
        let acp = self.acp.as_ref().and_then(super::acp::AcpHost::working);
        native.into_iter().chain(acp.map(program_name)).collect()
    }

    /// Ask whether to quit although an agent is working. `false` when none is.
    fn ask_about_agents(&mut self) -> bool {
        let names = self.working_agents();
        if names.is_empty() {
            return false;
        }
        self.confirm = Some(Confirm {
            message: t!("confirm.quit_while_agent_works", agent = names.join(", ")).to_string(),
            paths: Vec::new(),
            kind: ConfirmKind::QuitWhileAgentWorks,
        });
        true
    }

    /// The question is answered: quit, dropping what the user discarded.
    fn quit_now(&mut self) {
        self.confirm = None;
        self.finish_unsaved_walk(None);
    }

    /// Answer the question about a working agent, if it is the one open:
    /// `y` or the keymap's quit key quits; `n`, Esc and Enter stay.
    pub(super) fn quit_confirm_key(&mut self, key: KeyEvent) -> bool {
        if !self.quit_question_open() {
            return false;
        }
        if self.is_quit_chord(&key) {
            self.quit_now();
            return true;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') => self.quit_now(),
            KeyCode::Char('n' | 'N') | KeyCode::Esc | KeyCode::Enter => {
                self.confirm = None;
                self.forget_unsaved_walk();
                self.status = t!("status.quit_cancelled").to_string();
            }
            _ => {}
        }
        true
    }
}

/// The program of an `ai_agents` command line, without its folder.
#[cfg(feature = "ai")]
fn program_name(command: &str) -> String {
    let program = command.split_whitespace().next().unwrap_or(command);
    std::path::Path::new(program)
        .file_name()
        .map_or_else(|| program.into(), |name| name.to_string_lossy())
        .into_owned()
}

#[cfg(all(test, unix, feature = "ai"))]
mod tests;
