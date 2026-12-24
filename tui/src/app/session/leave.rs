//! What the App drops when another folder becomes the workspace.

use super::App;
use crate::app::{AppFlags, ProjectHistory};

impl App {
    /// Drop what belongs to one project: its cached and recent task
    /// commands and its breakpoints. The new project's own are read from its
    /// session entry, so nothing carries over to be saved under it (T964).
    /// An agent working in the old folder stops, and the watched-file scan
    /// starts over (T1094).
    pub(super) fn forget_project_state(&mut self) {
        self.flags.remove(AppFlags::PROJECT_SESSION_LOADED);
        self.project_command_cache = crate::tasks::lifecycle::LifecycleCommands::default();
        self.project_history = ProjectHistory::default();
        self.project_last_command = None;
        self.project_last_run = None;
        #[cfg(feature = "ai")]
        self.acp_leave_workspace();
        self.reset_watch_scan();
        self.breakpoints.clear();
        self.dap.set_function_breakpoints(Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use crate::app::cov4::{app_at, temp};

    /// The old project's environment was kept for the next one (T1094).
    #[test]
    fn the_next_project_does_not_inherit_the_environment() {
        let (one, two) = (temp("leave-env-one"), temp("leave-env-two"));
        let mut app = app_at(&one);
        app.project_env_source = Some(vix_project_env::Source::Venv);
        app.project_env_label = Some(".venv".to_string());
        app.switch_workspace(&two, &[]);
        assert_eq!(app.project_env_source, None);
        assert_eq!(app.project_env_segment(), "");
        let _ = std::fs::remove_dir_all(&one);
        let _ = std::fs::remove_dir_all(&two);
    }

    /// The agent works in the folder it was started in (T1094).
    #[cfg(all(unix, feature = "ai"))]
    #[test]
    fn an_agent_stops_when_the_project_changes() {
        let other = temp("leave-agent-other");
        let mut app = crate::app::acp::host_tests::started("leave-agent");
        assert!(app.acp_running());
        app.switch_workspace(&other, &[]);
        assert!(!app.acp_running());
        let stopped = t!("status.acp_stopped").to_string();
        assert!(app.messages.items.iter().any(|m| m.text == stopped));
        let _ = std::fs::remove_dir_all(&other);
    }
}
