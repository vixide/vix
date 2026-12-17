//! Coexisting with Emacs on one folder (T1013): Emacs marks a file it is
//! editing with a lock beside it, `.#name`, a symbolic link (or, where links
//! are not available, a small file) whose target names the owner: user
//! name, host name, process id and boot time. Saving a file with such a lock asks first; Vix
//! never creates or removes one.
//!
//! Vix cannot tell a lock a crashed Emacs left behind from a live one
//! without reading the process table, so any lock asks, and the question
//! names the owner so the user can judge.

use std::path::{Path, PathBuf};

use vix_input::{KeyCode, KeyEvent};

use super::{App, Confirm, ConfirmKind};

/// The longest owner text shown in the question.
const MAX_OWNER_CHARS: usize = 120;

/// The owner Emacs's lock beside `path` names, if there is a lock: the
/// link's target, or a lock file's first line, with control characters
/// dropped and cut to [`MAX_OWNER_CHARS`].
pub(crate) fn emacs_lock_owner(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let lock = path.with_file_name(format!(".#{name}"));
    let meta = std::fs::symlink_metadata(&lock).ok()?;
    let raw = if meta.file_type().is_symlink() {
        std::fs::read_link(&lock)
            .ok()?
            .to_string_lossy()
            .into_owned()
    } else if meta.is_file() && meta.len() <= 4096 {
        let text = std::fs::read_to_string(&lock).ok()?;
        text.lines().next().unwrap_or_default().to_string()
    } else {
        return None;
    };
    let owner: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_OWNER_CHARS)
        .collect();
    Some(if owner.trim().is_empty() {
        "?".to_string()
    } else {
        owner
    })
}

impl App {
    /// Write `content` to `path` for an Org command that changes a file
    /// other than the active buffer (archive, the agenda's `t`, capture to
    /// a file, roam): refused, with an error naming the owner, when Emacs
    /// holds the file's lock; otherwise as the authority writes.
    ///
    /// # Errors
    /// The lock, or the authority's write error.
    pub(super) fn org_write(path: &Path, content: &[u8]) -> std::io::Result<()> {
        if crate::authority::current().is_local()
            && let Some(owner) = emacs_lock_owner(path)
        {
            let text = t!("msg.org_write_locked", path = path.display(), owner = owner);
            return Err(std::io::Error::other(text.to_string()));
        }
        crate::authority::current().write(path, content)
    }

    /// Whether the save about to happen must ask first because Emacs holds
    /// the active file's lock; asks when so. A file the user already chose
    /// to save anyway passes once. Only local files are checked: a remote
    /// workspace's lock is the remote side's.
    pub(super) fn emacs_lock_asks(&mut self) -> bool {
        let Some(path) = self.active_path() else {
            return false;
        };
        if self.emacs_lock_ack.take().is_some_and(|p| p == path) {
            return false;
        }
        if !crate::authority::current().is_local() {
            return false;
        }
        let Some(owner) = emacs_lock_owner(&path) else {
            return false;
        };
        // A save the user did not ask for (auto-save) is skipped without a
        // question: the buffer stays unsaved until the user saves it.
        if self
            .editor
            .flags
            .contains(crate::editor::Flags::AUTOMATIC_SAVE)
        {
            return true;
        }
        self.confirm = Some(Confirm {
            message: t!("confirm.emacs_lock", path = path.display(), owner = owner).to_string(),
            paths: vec![path],
            kind: ConfirmKind::EmacsLock,
        });
        true
    }

    /// Answer the Emacs-lock question, if it is the one open; `false`
    /// leaves the key to the other questions.
    pub(super) fn emacs_lock_confirm_key(&mut self, key: KeyEvent) -> bool {
        if self.confirm.as_ref().map(|c| c.kind) != Some(ConfirmKind::EmacsLock) {
            return false;
        }
        self.emacs_lock_key(key);
        true
    }

    /// `y` saves anyway (the lock stays where it is), `n` or Esc cancels.
    fn emacs_lock_key(&mut self, key: KeyEvent) {
        let path: Option<PathBuf> = self.confirm.as_ref().and_then(|c| c.paths.first().cloned());
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                self.confirm = None;
                let Some(path) = path else {
                    return;
                };
                if let Some(i) = self
                    .editor
                    .tabs
                    .iter()
                    .position(|t| t.path.as_deref() == Some(path.as_path()))
                {
                    self.editor.active = i;
                    self.emacs_lock_ack = Some(path);
                    self.run_action("file.save");
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.status = t!("status.save_cancelled_lock").to_string();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::cov4::{app_at, temp};
    #[cfg(unix)] // only the Unix tests make locks (symlinks)
    use {super::emacs_lock_owner, crate::app::ConfirmKind, crate::app::cov4::key};

    /// A workspace with `a.org` open and edited, and the file's path.
    fn edited(tag: &str) -> (crate::app::App, std::path::PathBuf) {
        let dir = temp(tag);
        let file = dir.join("a.org");
        std::fs::write(&file, "* one\n").unwrap();
        let mut app = app_at(&dir);
        app.open_initial(&file);
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_content("* two\n");
        app.editor.active_tab_mut().unwrap().dirty = true;
        (app, file)
    }

    /// T1013: a lock link names its owner; a lock file's first line does;
    /// no lock, no owner; control characters never reach the question.
    #[cfg(unix)]
    #[test]
    fn the_lock_names_its_owner() {
        let dir = temp("emacs-lock-owner");
        let file = dir.join("n.org");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(emacs_lock_owner(&file), None);
        std::os::unix::fs::symlink("ann@box.4242:1700000000", dir.join(".#n.org")).unwrap();
        assert_eq!(
            emacs_lock_owner(&file).as_deref(),
            Some("ann@box.4242:1700000000")
        );
        std::fs::remove_file(dir.join(".#n.org")).unwrap();
        std::fs::write(dir.join(".#n.org"), "bob@host.7:1\u{1b}[31m\nmore").unwrap();
        assert_eq!(emacs_lock_owner(&file).as_deref(), Some("bob@host.7:1[31m"));
    }

    /// T1013: saving a file Emacs has locked asks first; `n` leaves the
    /// file as it was, `y` saves it, and the lock stays where it is.
    #[cfg(unix)]
    #[test]
    fn saving_a_file_emacs_has_locked_asks_first() {
        let (mut app, file) = edited("emacs-lock-save");
        let lock = file.with_file_name(".#a.org");
        std::os::unix::fs::symlink("ann@box.4242:1700000000", &lock).unwrap();
        app.run_action("file.save");
        assert_eq!(
            app.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::EmacsLock)
        );
        assert!(
            app.confirm
                .as_ref()
                .unwrap()
                .message
                .contains("ann@box.4242")
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "* one\n");
        app.on_key(key('n'));
        assert!(app.confirm.is_none());
        assert_eq!(app.status, t!("status.save_cancelled_lock").to_string());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "* one\n");
        app.run_action("file.save");
        app.on_key(key('y'));
        assert!(app.confirm.is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "* two\n");
        assert!(
            std::fs::symlink_metadata(&lock).is_ok(),
            "Vix never removes the lock"
        );
        // The next save asks again: saying yes covered one save.
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_content("* three\n");
        app.run_action("file.save");
        assert_eq!(
            app.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::EmacsLock)
        );
    }

    /// An automatic save of a locked file is skipped quietly: no question,
    /// nothing written, the buffer still unsaved.
    #[cfg(unix)]
    #[test]
    fn an_automatic_save_of_a_locked_file_is_skipped_quietly() {
        let (mut app, file) = edited("emacs-lock-auto");
        std::os::unix::fs::symlink("ann@box.4242:1700000000", file.with_file_name(".#a.org"))
            .unwrap();
        assert!(!app.write_active_to_disk_automatically());
        assert!(app.confirm.is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "* one\n");
        assert!(app.editor.active_tab().unwrap().dirty);
    }

    /// T1013: archiving into a file Emacs has locked writes nothing, says
    /// whose lock it is, and leaves the subtree in the buffer.
    #[cfg(unix)]
    #[test]
    fn archiving_into_a_locked_archive_file_is_refused() {
        let dir = temp("emacs-lock-archive");
        let file = dir.join("a.org");
        std::fs::write(&file, "* one\n* two\n").unwrap();
        let archive = dir.join("a.org_archive");
        std::fs::write(&archive, "* old\n").unwrap();
        std::os::unix::fs::symlink("ann@box.4242:1700000000", dir.join(".#a.org_archive")).unwrap();
        let mut app = app_at(&dir);
        app.open_initial(&file);
        app.run_action("org.archive.subtree");
        assert_eq!(std::fs::read_to_string(&archive).unwrap(), "* old\n");
        assert_eq!(app.editor.active_tab().unwrap().text(), "* one\n* two\n");
        let texts: Vec<String> = app.messages.items.iter().map(|m| m.text.clone()).collect();
        assert!(
            texts.iter().any(|t| t.contains("ann@box.4242")),
            "{texts:?}"
        );
    }

    /// T1013: the writer capture and roam use refuses a locked file and
    /// writes an unlocked one.
    #[cfg(unix)]
    #[test]
    fn the_org_writer_refuses_a_locked_file() {
        let dir = temp("emacs-lock-writer");
        let mut app = app_at(&dir);
        let target = dir.join("inbox.org");
        std::fs::write(&target, "* inbox\n").unwrap();
        std::os::unix::fs::symlink("ann@box.4242:1700000000", dir.join(".#inbox.org")).unwrap();
        assert!(!app.roam_write_and_open(&target, "* inbox\n** new\n"));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "* inbox\n");
        let free = dir.join("free.org");
        assert!(app.roam_write_and_open(&free, "* free\n"));
        assert_eq!(std::fs::read_to_string(&free).unwrap(), "* free\n");
    }

    /// Without a lock the save goes through as before.
    #[test]
    fn saving_without_a_lock_does_not_ask() {
        let (mut app, file) = edited("emacs-lock-none");
        app.run_action("file.save");
        assert!(app.confirm.is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "* two\n");
    }
}
