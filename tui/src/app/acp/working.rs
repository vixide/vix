//! Whether an ACP agent runs, and whether it is in the middle of something.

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
    /// Whether an agent process is running (for tests and the status line).
    #[must_use]
    pub fn acp_running(&self) -> bool {
        self.acp.is_some()
    }
}
