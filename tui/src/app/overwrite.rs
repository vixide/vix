//! The y/n questions before a file is replaced: Save As onto an existing
//! file (T654) and Export Selected Rows onto one (T1052). Both name the
//! file with `confirm.save_as_overwrite`; `n` or Esc writes nothing. Also
//! what to say when replacing a file fails ([`save_failure_message`]).

use std::io;
use std::path::Path;

use vix_input::{KeyCode, KeyEvent};

use super::{App, ConfirmKind, PromptKind};
use crate::authority::RemoteSaveError;

/// What to say when saving `path` failed with `e`: a remote workspace's own
/// refusals (T1121, T1125) in the user's language, else the error as it is.
pub(super) fn save_failure_message(path: &Path, e: &io::Error) -> String {
    let path = path.display();
    match RemoteSaveError::of(e) {
        Some(RemoteSaveError::Incomplete) => t!("msg.save_incomplete", path = path).to_string(),
        Some(RemoteSaveError::NoRecoveryCopy) => {
            t!("msg.save_no_recovery_copy", path = path).to_string()
        }
        Some(RemoteSaveError::PutBack { reason }) => {
            t!("msg.save_put_back", path = path, error = reason).to_string()
        }
        Some(RemoteSaveError::CopyKept { copy, reason }) => t!(
            "msg.save_copy_kept",
            path = path,
            copy = copy.display(),
            error = reason
        )
        .to_string(),
        _ => t!("msg.save_failed_path", path = path, error = e).to_string(),
    }
}

impl App {
    /// A confirm raised over the tool surfaces (Cowork's terminal sharing):
    /// it takes every key.
    pub(super) fn raised_confirm_key(&mut self, key: KeyEvent) -> bool {
        self.confirm_key(key);
        true
    }

    /// Whether one of Cowork's terminal-sharing questions is open: the
    /// `CoworkConfirm` overlay.
    pub(super) fn cowork_question_open(&self) -> bool {
        matches!(
            self.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::CoworkShareTerminal | ConfirmKind::CoworkTerminalInput)
        )
    }

    /// Whether a question is open that must be drawn over, and answered
    /// before, the grid or edit surface it was asked from: the `GridQuestion`
    /// overlay. Export Selected Rows' path or overwrite question (T1052), and a
    /// save's conflict or lock question (T1118), which an edit surface's own
    /// Save can raise.
    pub(super) fn grid_question_open(&self) -> bool {
        self.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::GridExport)
            || matches!(
                self.confirm.as_ref().map(|c| c.kind),
                Some(
                    ConfirmKind::GridExportOverwrite
                        | ConfirmKind::SaveConflict
                        | ConfirmKind::EmacsLock
                )
            )
    }

    /// A key for the `GridQuestion` overlay: the prompt's or the confirm's.
    pub(super) fn grid_question_key(&mut self, key: KeyEvent) -> bool {
        if self.prompt.is_some() {
            self.prompt_key(key);
        } else {
            self.confirm_key(key);
        }
        true
    }

    /// Answer the Save As overwrite question, when it is the open confirm.
    /// True when `key` was taken.
    pub(super) fn save_as_confirm_key(&mut self, key: KeyEvent) -> bool {
        let Some(target) = self.save_as_overwrite.clone() else {
            return false;
        };
        let asking = self
            .confirm
            .as_ref()
            .is_some_and(|c| c.paths.as_slice() == std::slice::from_ref(&target));
        if !asking {
            // A different confirm replaced it: forget the stale target.
            self.save_as_overwrite = None;
            return false;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                self.confirm = None;
                self.save_as_overwrite = None;
                self.save_active_as_now(target);
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.save_as_overwrite = None;
                self.status = t!("status.save_as_cancelled").into();
            }
            _ => {}
        }
        true
    }

    /// Answer the grid export's overwrite question (T1052): `y` writes the
    /// rows over the file, `n` or Esc writes nothing. True when `key` was
    /// taken.
    pub(super) fn grid_export_confirm_key(&mut self, key: KeyEvent) -> bool {
        if self.confirm.as_ref().map(|c| c.kind) != Some(ConfirmKind::GridExportOverwrite) {
            return false;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                let path = self.confirm.take().and_then(|c| c.paths.into_iter().next());
                if let Some(path) = path {
                    self.write_grid_export(&path);
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.grid_host.export = None;
                self.status = t!("status.grid_export_cancelled").into();
            }
            _ => {}
        }
        true
    }
}
