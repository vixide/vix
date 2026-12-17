//! Opening files in the Vix that owns the terminal (T1048), the App's half:
//! the socket a new local terminal names in `VIX_FORWARD_SOCKET`, the
//! `EDITOR`/`GIT_EDITOR` it gets, and the requests `vix` sends from such a
//! terminal, acted on here on the main loop ([`App::poll_forward`] from
//! [`App::tick`]). The protocol and the socket are
//! `vix_terminal::forward`'s; the client is `crate::forward_cli`.
//!
//! Spec: `crates/vix-terminal/spec/index.md`, "Opening files in this Vix".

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

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::App;
#[cfg(unix)]
use super::Focus;
#[cfg(unix)]
use vix_terminal::forward as fwd;

/// This Vix's forwarding socket and the `vix --wait` clients waiting on it.
#[derive(Default)]
pub(crate) struct Forward {
    /// The listening socket, made when the first local terminal opens.
    #[cfg(unix)]
    server: Option<fwd::Server>,
    /// Clients waiting for their tabs to close.
    #[cfg(unix)]
    waiters: Vec<Waiter>,
    /// Making the socket failed once: not tried again this run.
    unavailable: bool,
    /// Where the socket goes instead of the runtime directory (tests).
    pub(crate) dir: Option<PathBuf>,
}

/// A `vix --wait` client and the tabs (canonical paths) it waits on.
#[cfg(unix)]
struct Waiter {
    /// Where [`fwd::Message::Closed`] goes.
    connection: fwd::Connection,
    /// The files forwarded; the wait ends when none is open in a tab.
    paths: Vec<PathBuf>,
}

#[cfg(unix)]
impl Drop for Forward {
    /// Tell every waiting client the editor is quitting (it then exits
    /// non-zero); the server's own drop removes the socket.
    fn drop(&mut self) {
        for waiter in &mut self.waiters {
            let _ = waiter.connection.send(&fwd::Message::Quit);
        }
    }
}

impl App {
    /// The variables a new terminal gets so that `vix` typed in it opens
    /// here (T1048). Only an empty `VIX_FORWARD_SOCKET` (so one inherited
    /// from an outer Vix's terminal is not passed on) when the
    /// `terminal_forward` setting is off, the workspace is not local (a
    /// remote shell cannot reach this socket), the platform has no socket
    /// (Windows) or the socket cannot be made.
    pub(super) fn forward_env(&mut self) -> Vec<(OsString, OsString)> {
        let none = || {
            vec![(
                OsString::from(vix_terminal::forward::ENV_SOCKET),
                OsString::new(),
            )]
        };
        if !self.settings.editor_behavior.terminal_forward
            || !crate::authority::current().is_local()
        {
            return none();
        }
        let Some(socket) = self.forward_socket() else {
            return none();
        };
        let project = project_env();
        let user_set = |name: &str| {
            project
                .iter()
                .find(|(k, _)| k == name)
                .map_or_else(
                    || std::env::var_os(name),
                    |(_, v)| v.clone().map(OsString::from),
                )
                .is_some_and(|v| !v.is_empty())
        };
        let root = self.root.clone();
        terminal_env(
            &socket,
            std::env::current_exe().ok().as_deref(),
            user_set,
            || git_core_editor_set(&root),
        )
    }

    /// The socket's path, making the socket the first time.
    #[cfg(unix)]
    fn forward_socket(&mut self) -> Option<PathBuf> {
        if let Some(server) = &self.forward.server {
            return Some(server.path().to_path_buf());
        }
        if self.forward.unavailable {
            return None;
        }
        let made = self
            .forward
            .dir
            .clone()
            .or_else(runtime_dir)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|dir| fwd::Server::bind(&dir));
        match made {
            Ok(server) => {
                let path = server.path().to_path_buf();
                self.forward.server = Some(server);
                Some(path)
            }
            Err(e) => {
                self.forward.unavailable = true;
                self.messages
                    .warn(t!("msg.forward_unavailable", error = e).to_string());
                None
            }
        }
    }

    /// No socket on this platform: nothing is forwarded.
    #[cfg(not(unix))]
    fn forward_socket(&mut self) -> Option<PathBuf> {
        let _ = (&self.forward.dir, self.forward.unavailable);
        None
    }

    /// Act on what `vix` in a terminal sent, and end the waits whose tabs
    /// are all closed. Called every tick.
    #[cfg(unix)]
    pub fn poll_forward(&mut self) {
        let mut requests = Vec::new();
        if let Some(server) = &self.forward.server {
            while let Some(request) = server.try_recv() {
                requests.push(request);
            }
        }
        for request in requests {
            self.handle_forward(request);
        }
        if self.forward.waiters.is_empty() {
            return;
        }
        let open: Vec<PathBuf> = self
            .editor
            .tabs
            .iter()
            .filter_map(|t| t.path.clone())
            .collect();
        self.forward.waiters.retain_mut(|waiter| {
            if waiter.paths.iter().any(|p| open.contains(p)) {
                return true;
            }
            let _ = waiter.connection.send(&fwd::Message::Closed);
            false
        });
    }

    /// Nothing is forwarded on this platform.
    #[cfg(not(unix))]
    pub fn poll_forward(&mut self) {}

    /// Whether any `vix --wait` is waiting on a tab here.
    #[cfg(unix)]
    #[must_use]
    pub fn forward_waiting(&self) -> usize {
        self.forward.waiters.len()
    }

    /// Open one forwarded request's files (at their line and column) and add
    /// its folders to the workspace, as **Add Folder to Workspace** does;
    /// hide the terminal so the files show; reply; keep a waiting client.
    #[cfg(unix)]
    fn handle_forward(&mut self, request: fwd::Request) {
        let fwd::Request {
            message,
            mut connection,
            ..
        } = request;
        let fwd::Message::Open {
            files,
            folders,
            wait,
        } = message
        else {
            return;
        };
        for folder in &folders {
            self.workspace_add_folder(&folder.to_string_lossy());
        }
        let mut opened = Vec::new();
        for target in &files {
            self.with_jump(|s| {
                if s.open_target(&target.path) {
                    if let Some(line) = target.line {
                        let area = s.editor_view();
                        s.editor.goto(line, target.col, area);
                    }
                    opened.extend(s.active_path());
                }
            });
        }
        if !opened.is_empty() {
            self.terminals.set_shown(false);
            self.focus = Focus::Editor;
            self.status = if wait {
                t!("status.forward_waiting", count = opened.len()).to_string()
            } else {
                t!("status.forward_opened", count = opened.len()).to_string()
            };
        }
        let ok = fwd::Message::Ok {
            pid: std::process::id(),
            root: self.root.clone(),
        };
        if connection.send(&ok).is_err() || !wait {
            return;
        }
        if opened.is_empty() {
            let _ = connection.send(&fwd::Message::Closed);
        } else {
            self.forward.waiters.push(Waiter {
                connection,
                paths: opened,
            });
        }
    }
}

/// The workspace's activated environment (venv, direnv, mise) as the
/// terminal will get it: a `None` value is a variable it removes.
fn project_env() -> Vec<(String, Option<String>)> {
    let mut vars = Vec::new();
    vix_project_env::apply_to(|key, value| vars.push((key.to_string(), value.map(String::from))));
    vars
}

/// Where the socket goes: `$XDG_RUNTIME_DIR/vix`, else `<data dir>/run`
/// (never the real runtime directory in tests).
#[cfg(unix)]
fn runtime_dir() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !vix_fileops::user_dirs::is_isolated());
    runtime
        .map(|dir| dir.join("vix"))
        .or_else(|| vix_fileops::user_dirs::data_dir("vix").map(|d| d.join("run")))
}

/// The variables for a terminal whose `vix` forwards to `socket`:
/// [`fwd::ENV_SOCKET`] always; with the executable `exe` known, `EDITOR`
/// unless the user set `EDITOR` or `VISUAL`, and `GIT_EDITOR` unless the
/// user set any of `GIT_EDITOR`, `VISUAL` or `EDITOR` or git's
/// `core.editor` (git's own order is `GIT_EDITOR`, `core.editor`, `VISUAL`,
/// `EDITOR`, so an editor the user chose still wins). `VISUAL` is never set.
/// `user_set` says whether a variable has a non-empty value;
/// `core_editor` whether git has a `core.editor`, asked only when it decides.
pub(super) fn terminal_env(
    socket: &Path,
    exe: Option<&Path>,
    user_set: impl Fn(&str) -> bool,
    core_editor: impl FnOnce() -> bool,
) -> Vec<(OsString, OsString)> {
    let mut env = vec![(
        OsString::from(vix_terminal::forward::ENV_SOCKET),
        socket.as_os_str().to_os_string(),
    )];
    let Some(editor) = exe.and_then(editor_command) else {
        return env;
    };
    let chose = |names: &[&str]| names.iter().any(|n| user_set(n));
    if !chose(&["EDITOR", "VISUAL"]) {
        env.push(("EDITOR".into(), editor.clone().into()));
    }
    if !chose(&["GIT_EDITOR", "VISUAL", "EDITOR"]) && !core_editor() {
        env.push(("GIT_EDITOR".into(), editor.into()));
    }
    env
}

/// Whether git, run in `root`, has a non-empty `core.editor` (the user's,
/// system or repository config). No git, no value, or a build without the
/// `git` feature is `false`.
#[cfg(feature = "git")]
fn git_core_editor_set(root: &Path) -> bool {
    crate::git::run(root, &["config", "--get", "core.editor"]).is_ok_and(|v| !v.trim().is_empty())
}

/// Without the `git` feature Vix does not run git: no `core.editor` is seen.
#[cfg(not(feature = "git"))]
fn git_core_editor_set(_root: &Path) -> bool {
    false
}

/// `<exe> --wait` as a shell command line (git and most tools run `$EDITOR`
/// through `sh -c`): the path as it is when it needs no quoting, else in
/// single quotes. `None` for a path that is not UTF-8.
pub(super) fn editor_command(exe: &Path) -> Option<String> {
    let path = exe.to_str()?;
    let plain = !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%=".contains(c));
    Some(if plain {
        format!("{path} --wait")
    } else {
        format!("'{}' --wait", path.replace('\'', r"'\''"))
    })
}

#[cfg(test)]
mod tests;
