//! Whether an ACP agent runs or may run, and whether it is in the middle of
//! something.

use super::{AcpHost, App};

impl AcpHost {
    /// Its command line, while a turn runs or a request waits for an answer.
    pub(in crate::app) fn working(&self) -> Option<&str> {
        let busy = self.client.phase() == vix_acp::Phase::Prompting
            || self.asking.is_some()
            || !self.queue.is_empty();
        busy.then_some(self.command.as_str())
    }
}

impl App {
    /// Whether an agent may start in this workspace; the status line says why
    /// not. An agent runs on this machine, so it can't work on remote files
    /// (T1094), and it needs a trusted workspace.
    pub(super) fn acp_allowed(&mut self) -> bool {
        let refusal = if !crate::authority::current().is_local() {
            t!("status.acp_local_only")
        } else if !self.workspace_trusted() {
            t!("status.acp_untrusted")
        } else {
            return true;
        };
        self.status = refusal.to_string();
        // Trusted once, and changed since (T948): ask now.
        self.ask_about_changed_files();
        false
    }

    /// Stop the agent before another folder becomes the workspace: it works
    /// in the old one, and its requests are checked against the open one.
    pub(in crate::app) fn acp_leave_workspace(&mut self) {
        if self.acp_running() {
            self.acp_stop();
            self.messages.info(t!("status.acp_stopped").to_string());
        }
    }

    /// Whether an agent process is running (for tests and the status line).
    #[must_use]
    pub fn acp_running(&self) -> bool {
        self.acp.is_some()
    }
}
