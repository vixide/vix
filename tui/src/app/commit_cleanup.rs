//! Cleanup before commit (T938), as the "before commit" checks of an IDE's
//! commit dialog: with `cleanup_on_commit` on, Git → Commit first cleans up
//! every fully staged file, stages the result and says what changed, then
//! commits.
//!
//! Each file gets Code Cleanup's whitespace pass (`vix_textops::cleanup`) and,
//! when `save.prettier_languages` lists its language, Prettier, straight on
//! disk. A file open in a clean tab whose language server is configured then
//! gets that server's organize imports (`source.organizeImports`) and, unless
//! Prettier owns it, its formatting, one file at a time; a step that gets no
//! answer within [`STEP_TIMEOUT`] is skipped. So does a file that is not open,
//! in a tab opened for the cleanup and closed after it (T946), when its server
//! is already running and ready. A staged file that also has
//! unstaged changes is skipped whole (cleaning it would stage the unstaged
//! hunks), and so is one with unsaved edits in a tab.
//!
//! Spec: `crates/vix-git/spec/git-panel/index.md` ("Cleanup before commit").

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

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vix_format_tool::prettier::{self, PrettierError};

use super::App;
use super::ide_parity::CodeActionIntent;
use crate::geo::Geo as _;

/// How long one language-server step (organize imports, formatting) may take
/// before the cleanup moves on without it.
const STEP_TIMEOUT: Duration = Duration::from_secs(3);

/// A file waiting for, or in, the language-server steps.
#[derive(Debug, Clone)]
pub(crate) struct LspFile {
    /// The file's path, as its tab holds it.
    path: PathBuf,
    /// The path relative to the workspace root, as `git status` gave it.
    rel: String,
    /// The file's text before the language-server steps.
    before: String,
    /// Whether to ask the server to format it (Prettier did not).
    format: bool,
    /// Not open in a tab: opened for its steps and closed after them (T946).
    borrow: bool,
}

/// Which language-server step a file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LspStep {
    /// Waiting for the `source.organizeImports` code actions.
    Organize,
    /// Waiting for the formatting edits.
    Format,
}

/// A cleanup before commit that waits on a language server.
#[derive(Debug, Clone)]
pub(crate) struct CommitCleanup {
    /// The commit message, committed once the cleanup is done.
    message: String,
    /// Files still waiting for the language-server steps.
    queue: VecDeque<LspFile>,
    /// The file in a step, the step and when it is given up.
    current: Option<(LspFile, LspStep, Instant)>,
    /// Files the cleanup changed and staged again.
    changed: Vec<String>,
    /// Partly staged files left alone.
    partly_staged: Vec<String>,
    /// Files with unsaved edits in a tab, left alone.
    unsaved: Vec<String>,
    /// The tab that was active when the commit began.
    active_before: usize,
}

impl CommitCleanup {
    /// A cleanup for a commit of `message`, begun with tab `active` active.
    fn new(message: &str, active: usize) -> Self {
        CommitCleanup {
            message: message.to_string(),
            queue: VecDeque::new(),
            current: None,
            changed: Vec::new(),
            partly_staged: Vec::new(),
            unsaved: Vec::new(),
            active_before: active,
        }
    }

    /// Note that `rel` changed, once.
    fn note_changed(&mut self, rel: &str) {
        if !self.changed.iter().any(|c| c == rel) {
            self.changed.push(rel.to_string());
        }
    }
}

impl App {
    /// Clean up the staged files, then commit with `message` (already
    /// trimmed and non-empty). Commits at once unless a language-server step
    /// is pending; then [`App::poll_commit_cleanup`] and the replies finish it.
    pub(super) fn begin_commit_cleanup(&mut self, message: &str) {
        if self.commit_cleanup.is_some() {
            self.status = t!("status.commit_cleanup_busy").to_string();
            return;
        }
        let status = crate::git::status_with(
            &self.root,
            &crate::git::PathScope::Repository,
            self.git_filters(),
        );
        let targets = crate::git::cleanup_targets(&status);
        let mut cc = CommitCleanup::new(message, self.editor.active);
        cc.partly_staged = targets.partly_staged;
        for rel in targets.files {
            self.clean_staged_file(&mut cc, &rel);
        }
        if !cc.changed.is_empty() {
            self.reload_clean_buffers();
        }
        if !cc.queue.is_empty() {
            self.status = t!("status.commit_cleanup_running", count = cc.queue.len()).to_string();
        }
        self.commit_cleanup = Some(cc);
        self.advance_commit_cleanup();
    }

    /// The on-disk half for one fully staged file: whitespace and Prettier,
    /// written and staged when they changed it; then queue it for the
    /// language server when it is open in a tab that server handles.
    fn clean_staged_file(&mut self, cc: &mut CommitCleanup, rel: &str) {
        let path = self.root.join(rel);
        let tab = self.tab_for_path(&path);
        if tab.is_some_and(|i| self.editor.tabs.get(i).is_some_and(|t| t.dirty)) {
            cc.unsaved.push(rel.to_string());
            return;
        }
        // Not text (binary, or not UTF-8), or gone: nothing to clean.
        let disk = crate::authority::current();
        let Ok(before) = disk.read_to_string(&path) else {
            return;
        };
        let (mut text, _) = crate::textops::cleanup::cleanup(&before);
        let prettier_owned =
            prettier::is_enabled_for(&path, &self.settings.save.prettier_languages);
        if prettier_owned {
            match self.prettier_format_text(&path, &text) {
                Ok(out) => text = out,
                // Not installed, or the workspace is not trusted: no Prettier.
                Err(PrettierError::NotFound) => {}
                Err(e) => self.commit_cleanup_failed(rel, &e.to_string()),
            }
        }
        if text != before {
            if let Err(e) = disk.write_atomic(&path, text.as_bytes()) {
                self.commit_cleanup_failed(rel, &e.to_string());
                return;
            }
            if self.restage(rel) {
                cc.note_changed(rel);
            }
        }
        let tab_path = tab
            .and_then(|i| self.editor.tabs.get(i))
            .and_then(|t| t.path.clone());
        // One that is not open is worth it only when its server can answer
        // now: a commit does not start one, or wait for one to index.
        let served = match &tab_path {
            Some(p) => self.lsp.handles(p),
            None => self.lsp.readiness(&path) == crate::lsp::Readiness::Ready,
        };
        if served {
            cc.queue.push_back(LspFile {
                borrow: tab_path.is_none(),
                path: tab_path.unwrap_or(path),
                rel: rel.to_string(),
                before: text,
                format: !prettier_owned,
            });
        }
    }

    /// The tab for `file`'s steps: its own, or one opened for them.
    fn cleanup_tab(&mut self, file: &mut LspFile) -> Option<usize> {
        if let Some(idx) = self.tab_for_path(&file.path) {
            // Opened by the user since: not ours to close.
            file.borrow = false;
            return Some(idx);
        }
        if !file.borrow || self.editor.open(&file.path, false).is_err() {
            return None;
        }
        // Edits come back under the tab's own (canonical) path.
        file.path = self.editor.active_tab()?.path.clone()?;
        Some(self.editor.active)
    }

    /// Close the tab [`App::cleanup_tab`] opened for `file`. It was never the
    /// user's, so it does not join the closed tabs that can be reopened.
    fn return_cleanup_tab(&mut self, file: &LspFile) {
        if file.borrow
            && let Some(idx) = self.tab_for_path(&file.path)
        {
            let active = std::mem::replace(&mut self.editor.active, idx);
            if let Some(path) = self.editor.close_active() {
                self.lsp_close(&path);
            }
            // Tabs after it moved down by one.
            let active = if active > idx {
                active.minus(1)
            } else {
                active
            };
            self.editor.active = active.min(self.editor.tabs.len().minus(1));
        }
    }

    /// The index of the tab holding `path`, if one does.
    pub(super) fn tab_for_path(&self, path: &Path) -> Option<usize> {
        let canonical = crate::authority::current().canonicalize(path).ok();
        self.editor.tabs.iter().position(|t| {
            t.path
                .as_deref()
                .is_some_and(|p| p == path || canonical.as_deref() == Some(p))
        })
    }

    /// `git add` one cleaned file; reports a failure and returns `false`.
    fn restage(&mut self, rel: &str) -> bool {
        match crate::git::stage(&self.root, rel) {
            Ok(()) => true,
            Err(e) => {
                self.commit_cleanup_failed(rel, &super::git::git_error_text(&e));
                false
            }
        }
    }

    /// Report that the cleanup could not update `rel`.
    fn commit_cleanup_failed(&mut self, rel: &str, error: &str) {
        self.messages
            .error(t!("msg.commit_cleanup_failed", path = rel, error = error).to_string());
    }

    /// Start the language-server steps of the next queued file, or commit
    /// when none is left.
    fn advance_commit_cleanup(&mut self) {
        loop {
            let Some(cc) = self.commit_cleanup.as_mut() else {
                return;
            };
            if cc.current.is_some() {
                return;
            }
            let Some(mut file) = cc.queue.pop_front() else {
                self.finish_commit_cleanup();
                return;
            };
            // The tab may have closed, or been edited, while earlier files ran.
            let Some(idx) = self.cleanup_tab(&mut file) else {
                continue;
            };
            let dirty = self.editor.tabs.get(idx).is_some_and(|t| t.dirty);
            let Some(cc) = self.commit_cleanup.as_mut() else {
                return;
            };
            if dirty {
                cc.unsaved.push(file.rel);
                continue;
            }
            cc.current = Some((file, LspStep::Organize, deadline()));
            self.editor.active = idx;
            self.lsp_sync_active();
            self.code_action_intent = CodeActionIntent::CommitCleanup;
            self.request_code_action();
            return;
        }
    }

    /// The organize-imports reply for the file in its Organize step: apply
    /// the first edit, then ask for the formatting.
    pub(super) fn commit_cleanup_code_actions(&mut self, actions: Vec<crate::lsp::CodeAction>) {
        let in_organize = self
            .commit_cleanup
            .as_ref()
            .and_then(|cc| cc.current.as_ref())
            .is_some_and(|(_, step, _)| *step == LspStep::Organize);
        // A late reply after the step timed out changes nothing.
        if !in_organize {
            return;
        }
        let _ = self.apply_first_edit(actions);
        self.start_commit_format();
    }

    /// Move the current file from organizing to formatting (or finish it
    /// when its formatter is Prettier).
    fn start_commit_format(&mut self) {
        let Some((file, _, _)) = self
            .commit_cleanup
            .as_mut()
            .and_then(|cc| cc.current.take())
        else {
            return;
        };
        let Some(idx) = self.tab_for_path(&file.path).filter(|_| file.format) else {
            self.finish_commit_file(&file);
            return;
        };
        self.editor.active = idx;
        self.lsp_sync_active();
        let tab_size = u32::try_from(self.buffer_settings().tab_width).unwrap_or(4);
        self.lsp.request_formatting(&file.path, tab_size);
        if let Some(cc) = self.commit_cleanup.as_mut() {
            cc.current = Some((file, LspStep::Format, deadline()));
        }
    }

    /// Formatting edits for `path` landed (or were dropped as stale): finish
    /// the file when the cleanup was waiting on them.
    pub(super) fn commit_cleanup_formatted(&mut self, path: &Path) {
        let waiting = self
            .commit_cleanup
            .as_ref()
            .and_then(|cc| cc.current.as_ref())
            .is_some_and(|(f, step, _)| *step == LspStep::Format && f.path == path);
        if !waiting {
            return;
        }
        if let Some((file, _, _)) = self
            .commit_cleanup
            .as_mut()
            .and_then(|cc| cc.current.take())
        {
            self.finish_commit_file(&file);
        }
    }

    /// Give up a language-server step that has not answered in time.
    pub(super) fn poll_commit_cleanup(&mut self) {
        self.poll_commit_cleanup_at(Instant::now());
    }

    /// [`App::poll_commit_cleanup`] at `now`.
    fn poll_commit_cleanup_at(&mut self, now: Instant) {
        let step = self
            .commit_cleanup
            .as_ref()
            .and_then(|cc| cc.current.as_ref())
            .filter(|(_, _, until)| now >= *until)
            .map(|(_, step, _)| *step);
        match step {
            Some(LspStep::Organize) => self.start_commit_format(),
            Some(LspStep::Format) => {
                if let Some((file, _, _)) = self
                    .commit_cleanup
                    .as_mut()
                    .and_then(|cc| cc.current.take())
                {
                    self.finish_commit_file(&file);
                }
            }
            None => {}
        }
    }

    /// Whether a cleanup before commit is waiting on a language server.
    pub(super) fn commit_cleanup_pending(&self) -> bool {
        self.commit_cleanup.is_some()
    }

    /// Write the file's tab when the steps changed it, stage it, and go on.
    fn finish_commit_file(&mut self, file: &LspFile) {
        if let Some(idx) = self.tab_for_path(&file.path)
            && self.editor.tabs.get(idx).is_some_and(|t| t.dirty)
        {
            let active = std::mem::replace(&mut self.editor.active, idx);
            let written = self.write_active_to_disk();
            self.editor.active = active;
            let now = crate::authority::current().read_to_string(&file.path).ok();
            if written
                && now.as_deref() != Some(file.before.as_str())
                && self.restage(&file.rel)
                && let Some(cc) = self.commit_cleanup.as_mut()
            {
                cc.note_changed(&file.rel);
            }
        }
        self.return_cleanup_tab(file);
        self.advance_commit_cleanup();
    }

    /// Say what the cleanup did, put the active tab back and commit.
    fn finish_commit_cleanup(&mut self) {
        let Some(cc) = self.commit_cleanup.take() else {
            return;
        };
        if cc.active_before < self.editor.tabs.len() {
            self.editor.active = cc.active_before;
        }
        if cc.changed.is_empty() {
            self.messages
                .info(t!("msg.commit_cleanup_nothing").to_string());
        } else {
            self.messages
                .info(t!("msg.commit_cleanup_changed", files = cc.changed.join(", ")).to_string());
        }
        if !cc.partly_staged.is_empty() {
            self.messages.warn(
                t!(
                    "msg.commit_cleanup_skipped_partial",
                    files = cc.partly_staged.join(", ")
                )
                .to_string(),
            );
        }
        if !cc.unsaved.is_empty() {
            self.messages.warn(
                t!(
                    "msg.commit_cleanup_skipped_unsaved",
                    files = cc.unsaved.join(", ")
                )
                .to_string(),
            );
        }
        self.refresh_git();
        self.git_commit_now(&cc.message);
    }
}

/// When a step begun now is given up.
fn deadline() -> Instant {
    let now = Instant::now();
    now.checked_add(STEP_TIMEOUT).unwrap_or(now)
}

#[cfg(test)]
mod tests;
