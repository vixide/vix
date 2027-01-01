//! Keeping the undo and Local History stores bounded
//! (`vix_undo_store::retention`), off the UI thread.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::SystemTime;

use vix_undo_store::retention::{self, Limits, Swept};

use super::App;
use crate::messages::Level;

impl App {
    /// The key Local History files `path` under: its remote name in a remote
    /// workspace, so a local file with the same path does not share it.
    pub(super) fn history_key(&self, path: &Path) -> PathBuf {
        self.remote_identity(path)
            .map_or_else(|| path.to_path_buf(), PathBuf::from)
    }

    /// Sweep the two stores once, on a thread of its own.
    pub(super) fn start_history_sweep(&mut self) {
        if let Some((undo, history)) = retention::default_roots() {
            self.sweep_history_in(undo, history);
        }
    }

    /// [`Self::start_history_sweep`] over the stores at `undo` and `history`.
    fn sweep_history_in(&mut self, undo: PathBuf, history: PathBuf) {
        let limits = Limits::new(
            self.settings.misc.history_max_days,
            self.settings.misc.history_max_mb,
        );
        let (send, receive) = mpsc::channel::<Swept>();
        let spawned = std::thread::Builder::new()
            .name("vix-history-sweep".into())
            .spawn(move || {
                let _ = send.send(retention::sweep(&undo, &history, limits, SystemTime::now()));
            });
        if spawned.is_ok() {
            self.history_sweep = Some(receive);
        }
    }

    /// Say what a finished sweep removed.
    pub(super) fn poll_history_sweep(&mut self) {
        let Some(result) = self.history_sweep.as_ref().map(Receiver::try_recv) else {
            return;
        };
        match result {
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.history_sweep = None,
            Ok(swept) => {
                self.history_sweep = None;
                if swept.entries > 0 {
                    let size = super::ide_parity::format_bytes(swept.bytes);
                    self.messages.push(
                        Level::Info,
                        t!("msg.history_swept", count = swept.entries, size = size).to_string(),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "history_sweep/tests.rs"]
mod tests;
