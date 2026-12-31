//! One AI request in flight: what its reply is for, how it is stopped, and the
//! assistant processes still running.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::process::Child;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use super::{AiDest, AiMsg, App};
use crate::fileops::PrivateTempFile;

/// How long one AI request may take before it is stopped
/// (`spec/external-programs`, rule 4). The messages say ten minutes.
pub(super) const AI_DEADLINE: Duration = Duration::from_secs(600);

/// An assistant CLI, shared with the thread that reads it.
pub(super) type SharedChild = Arc<Mutex<Child>>;

/// Stop an assistant CLI.
pub(super) fn kill(child: &SharedChild) {
    // The reader never holds this lock across a blocking call.
    let _ = child.lock().unwrap_or_else(PoisonError::into_inner).kill();
}

/// The assistant CLIs that may still be running. A chat or edit request and a
/// ghost-text request can overlap, so there may be more than one.
#[derive(Default)]
pub(super) struct AiProcesses {
    /// The one just started, until whoever asked for it takes it.
    latest: Option<SharedChild>,
    /// Every one whose reader thread has not finished, with its prompt file.
    running: Vec<(Weak<Mutex<Child>>, Weak<PrivateTempFile>)>,
}

impl AiProcesses {
    /// Remember a CLI that was just started and the file it reads.
    pub(super) fn add(&mut self, child: &SharedChild, prompt: &Arc<PrivateTempFile>) {
        self.running.retain(|(child, _)| child.strong_count() > 0);
        self.running
            .push((Arc::downgrade(child), Arc::downgrade(prompt)));
        self.latest = Some(Arc::clone(child));
    }

    /// The CLI the last request started, if it started one.
    pub(super) fn take_latest(&mut self) -> Option<SharedChild> {
        self.latest.take()
    }

    /// Quitting: stop every one, and remove the prompt files their reader
    /// threads may not get to before the process ends.
    pub(super) fn stop_all(&mut self) {
        self.latest = None;
        for (child, prompt) in self.running.drain(..) {
            if let Some(child) = child.upgrade() {
                kill(&child);
            }
            if let Some(prompt) = prompt.upgrade() {
                prompt.remove();
            }
        }
    }

    /// The newest CLI's prompt file, while it exists.
    #[cfg(all(test, unix, feature = "tasks"))]
    pub(super) fn prompt_file(&self) -> Option<Arc<PrivateTempFile>> {
        self.running.last().and_then(|(_, prompt)| prompt.upgrade())
    }
}

/// A place other than an editor tab that a reply goes to, as it was when the
/// request was made. A reply for a place that has changed since is discarded.
/// Tabs are checked by [`crate::editor::TabVersion`].
enum Surface {
    /// The chat panel, holding this many turns, the question last.
    Chat {
        turns: usize,
        question: Option<String>,
    },
    /// The database workbench, its editor holding `sql`.
    #[cfg(feature = "sql")]
    Database { busy: bool, sql: String },
    /// A commit message for the repository at this root.
    #[cfg(feature = "git")]
    Commit { root: std::path::PathBuf },
}

impl Surface {
    fn of(app: &App, dest: AiDest) -> Option<Self> {
        match dest {
            AiDest::Panel => app.ai_panel.as_ref().map(|panel| Self::Chat {
                turns: panel.turns.len(),
                question: panel.turns.last().map(|turn| turn.text.clone()),
            }),
            #[cfg(feature = "sql")]
            AiDest::Db => app.db.as_ref().map(|db| Self::Database {
                busy: db.ai_busy(),
                sql: db.query.text(),
            }),
            #[cfg(feature = "git")]
            AiDest::GitCommitMessage => Some(Self::Commit {
                root: app.root.clone(),
            }),
            _ => None,
        }
    }

    fn unchanged(&self, app: &App) -> bool {
        match self {
            Self::Chat { turns, question } => app.ai_panel.as_ref().is_some_and(|panel| {
                panel.turns.len() == *turns
                    && panel.turns.last().map(|turn| &turn.text) == question.as_ref()
            }),
            #[cfg(feature = "sql")]
            Self::Database { busy, sql } => app
                .db
                .as_ref()
                .is_some_and(|db| db.ai_busy() == *busy && db.query.text() == *sql),
            // A prompt already open is the user's: a reply must not replace it.
            #[cfg(feature = "git")]
            Self::Commit { root } => app.prompt.is_none() && app.root == *root,
        }
    }
}

/// A background AI task whose captured output is applied when it finishes —
/// either replacing editor text (Annotate, Improve) or opening a new tab
/// (Summarize, Explain, Define).
pub(super) struct AiReplace {
    /// The tab the request was made from, as it was then.
    pub(super) source: Option<crate::editor::TabVersion>,
    /// Receiver for the captured result.
    pub(super) rx: Receiver<AiMsg>,
    /// Where to put the result.
    pub(super) dest: AiDest,
    /// Localized action label, for status messages.
    pub(super) label: String,
    /// The place a reply outside the editor goes to.
    surface: Option<Surface>,
    /// The assistant CLI, when the request runs one.
    child: Option<SharedChild>,
    /// When the request is given up.
    pub(super) deadline: Instant,
}

impl AiReplace {
    /// The task for the request just started, whose reply arrives on `rx`.
    pub(super) fn new(app: &mut App, rx: Receiver<AiMsg>, dest: AiDest, label: String) -> Self {
        let source = dest
            .tab_index()
            .and_then(|i| app.editor.tabs.get(i))
            .map(crate::editor::Tab::version);
        let now = Instant::now();
        Self {
            source,
            rx,
            dest,
            label,
            surface: Surface::of(app, dest),
            child: app.ai_cli.take_latest(),
            deadline: now.checked_add(AI_DEADLINE).unwrap_or(now),
        }
    }

    /// Stop the CLI; a request to a provider is left to end unheard.
    pub(super) fn stop(&self) {
        if let Some(child) = &self.child {
            kill(child);
        }
    }
}

impl App {
    /// Whether the place `task`'s reply goes to is still what it was asked
    /// for. When it is not, say the reply was discarded.
    pub(super) fn ai_surface_current(&mut self, task: &AiReplace) -> bool {
        let Some(surface) = task.surface.as_ref() else {
            return true;
        };
        if surface.unchanged(self) {
            return true;
        }
        let discarded = t!("msg.ai_reply_discarded", action = &task.label).to_string();
        // The same workbench, edited while it waited, is no longer busy.
        #[cfg(feature = "sql")]
        if let (Surface::Database { busy: true, .. }, Some(db)) = (surface, self.db.as_mut())
            && db.ai_busy()
        {
            db.ai_failed();
            db.message = Some(discarded.clone());
        }
        self.status.clone_from(&discarded);
        self.messages.warn(discarded);
        false
    }

    /// `ai.cancel`: give up the request in flight and stop its CLI.
    pub(super) fn ai_cancel(&mut self) {
        let Some(task) = self.ai_replace.take() else {
            self.status = t!("status.ai_nothing_to_cancel").to_string();
            return;
        };
        task.stop();
        let cancelled = t!("status.ai_cancelled", action = &task.label).to_string();
        if task.surface.as_ref().is_some_and(|s| s.unchanged(self)) {
            if let (AiDest::Panel, Some(panel)) = (task.dest, self.ai_panel.as_mut()) {
                panel.busy = false;
                panel.push(crate::ai_panel::Role::Error, cancelled.clone());
            }
            #[cfg(feature = "sql")]
            if let (AiDest::Db, Some(db)) = (task.dest, self.db.as_mut()) {
                db.ai_failed();
                db.message = Some(cancelled.clone());
            }
        }
        self.status = cancelled;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_panel::Role;
    use crate::app::cov4::{app_at, temp};
    use std::sync::mpsc::{Sender, channel};

    /// A task for `dest` whose reply the test sends.
    fn waiting(app: &mut App, dest: AiDest) -> Sender<AiMsg> {
        let (tx, rx) = channel();
        app.ai_replace = Some(AiReplace::new(app, rx, dest, "Test".to_string()));
        tx
    }

    /// Open the chat with a question asked and no answer yet.
    fn ask(app: &mut App) {
        app.open_ai_panel();
        let panel = app.ai_panel.as_mut().unwrap();
        panel.push(Role::User, "question".to_string());
        panel.busy = true;
    }

    fn discarded() -> String {
        t!("msg.ai_reply_discarded", action = "Test").to_string()
    }

    #[test]
    fn a_reply_for_a_closed_chat_is_discarded() {
        let mut app = app_at(&temp("ai-late-chat"));
        ask(&mut app);
        let reply = waiting(&mut app, AiDest::Panel);
        app.ai_panel = None;
        app.open_ai_panel();
        reply.send(AiMsg::Done("LATE".to_string())).unwrap();
        app.poll_ai_replace();
        assert!(app.ai_panel.as_ref().unwrap().turns.is_empty());
        assert_eq!(app.status, discarded());
    }

    #[cfg(feature = "sql")]
    #[test]
    fn sql_typed_while_waiting_is_kept() {
        let mut app = app_at(&temp("ai-late-sql"));
        app.db = Some(crate::db::Browser::new(Vec::new()));
        let reply = waiting(&mut app, AiDest::Db);
        app.db.as_mut().unwrap().query = vix_db::editor::Query::from_text("MY UNSENT WORK");
        reply.send(AiMsg::Done("SELECT 1;".to_string())).unwrap();
        app.poll_ai_replace();
        assert_eq!(app.db.as_ref().unwrap().query.text(), "MY UNSENT WORK");
        assert_eq!(app.status, discarded());
    }

    #[cfg(feature = "git")]
    #[test]
    fn a_commit_message_does_not_replace_an_open_prompt() {
        let mut app = app_at(&temp("ai-late-commit"));
        let reply = waiting(&mut app, AiDest::GitCommitMessage);
        app.run_action("file.save_as");
        let asked = app.prompt.as_ref().unwrap().title.clone();
        reply.send(AiMsg::Done("subject".to_string())).unwrap();
        app.poll_ai_replace();
        assert_eq!(app.prompt.as_ref().unwrap().title, asked);
        assert_eq!(app.status, discarded());
    }

    #[test]
    fn cancel_with_nothing_running_says_so() {
        let mut app = app_at(&temp("ai-cancel-none"));
        app.run_action("ai.cancel");
        assert_eq!(app.status, t!("status.ai_nothing_to_cancel").to_string());
    }

    /// Start an AI command that never answers.
    #[cfg(all(unix, feature = "tasks"))]
    fn stuck(tag: &str) -> App {
        let mut app = app_at(&temp(tag));
        app.settings.ai_command = "exec sleep 60".to_string();
        app.ai_to_new_tab("p", "text", "Test");
        assert!(app.ai_replace_running());
        app
    }

    /// The command's reader drops the prompt file once the command has ended.
    #[cfg(all(unix, feature = "tasks"))]
    fn wait_for_the_command_to_end(app: &App) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.ai_cli.prompt_file().is_some() {
            assert!(Instant::now() < deadline, "the command is still running");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(all(unix, feature = "tasks"))]
    #[test]
    fn cancel_stops_the_command_and_frees_the_slot() {
        let mut app = stuck("ai-cancel");
        app.run_action("ai.cancel");
        assert!(!app.ai_replace_running());
        assert_eq!(
            app.status,
            t!("status.ai_cancelled", action = "Test").to_string()
        );
        wait_for_the_command_to_end(&app);
    }

    #[cfg(all(unix, feature = "tasks"))]
    #[test]
    fn a_request_past_its_deadline_is_stopped() {
        let mut app = stuck("ai-deadline");
        app.ai_replace.as_mut().unwrap().deadline = Instant::now();
        app.poll_ai_replace();
        assert!(!app.ai_replace_running());
        assert!(
            app.status.contains(t!("msg.ai_timed_out").as_ref()),
            "{}",
            app.status
        );
        wait_for_the_command_to_end(&app);
    }
}
