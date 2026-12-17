//! The client half of opening files in the Vix that owns the terminal
//! (T1048): `vix FILE…` started in a Vix terminal (`VIX_FORWARD_SOCKET`
//! set) sends its files and folders to that Vix, says on stderr where they
//! went and exits; with `--wait` it first waits until their tabs are closed.
//! `--new-window` starts a Vix here instead. Anything that is not a plain
//! open of files and folders (the headless modes, `-`, `--diff`, `--tutor`,
//! a remote target, a `--script` or `--config-dir` run) never forwards, and a socket that does not answer means
//! a normal start.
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

use crate::cli::Cli;

/// The id of `--wait` in [`crate::cli::command`]'s matches.
const WAIT: &str = "wait";

/// The id of `--new-window` in [`crate::cli::command`]'s matches.
const NEW_WINDOW: &str = "new_window";

/// [`Cli`]'s own command plus `--wait` and `--new-window` ([`args`]), the
/// base [`crate::cli::command`] adds its other flags to.
pub(crate) fn base_command() -> clap::Command {
    <Cli as clap::CommandFactory>::command().args(args())
}

/// `--wait` and `--new-window`, added by [`crate::cli::command`] rather
/// than as [`Cli`] fields (a new field would be a semver-major change).
pub(crate) fn args() -> [clap::Arg; 2] {
    [
        clap::Arg::new(WAIT)
            .long("wait")
            .action(clap::ArgAction::SetTrue)
            .help(
                "In a Vix terminal, wait until the files sent to that Vix are closed before \
                 exiting, so `EDITOR=\"vix --wait\"` and `GIT_EDITOR` work (T1048). Vix's \
                 terminals set both that way unless you already set them. Outside a Vix \
                 terminal Vix starts as usual",
            ),
        clap::Arg::new(NEW_WINDOW)
            .long("new-window")
            .action(clap::ArgAction::SetTrue)
            .help(
                "In a Vix terminal, start a new Vix here instead of opening the files in \
                 the Vix that owns the terminal (T1048)",
            ),
    ]
}

/// `--wait` and `--new-window` as given in `args` (the program name
/// first); both `false` when the arguments do not parse.
#[must_use]
pub fn flags_from<I, T>(args: I) -> (bool, bool)
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    crate::cli::command()
        .try_get_matches_from(args)
        .map_or((false, false), |m| {
            (m.get_flag(WAIT), m.get_flag(NEW_WINDOW))
        })
}

/// Whether these arguments are a plain open of files and folders, the only
/// thing forwarded: not a headless mode (`--version`, `--mcp`,
/// `--remote-agent`, `--doctor`, the settings bundle and plugin commands;
/// `--notebook-text` has returned before this is asked), not `-`,
/// `--diff` or `--tutor`, not a remote target, and at least one path. A
/// headless mode added later must be refused here too.
#[must_use]
pub fn forwardable(cli: &Cli) -> bool {
    let headless = cli.version
        || cli.mcp
        || cli.remote_agent
        || cli.doctor
        || cli.export_settings.is_some()
        || cli.import_settings.is_some()
        || cli.plugin.is_some();
    let remote = |p: &std::path::PathBuf| {
        let s = p.to_string_lossy();
        s.contains("://") || s.starts_with("/ssh:")
    };
    !headless
        && !cli.tutor
        && cli.diff.is_none()
        && !cli.files.is_empty()
        && !cli.files.iter().any(|p| p.as_os_str() == "-" || remote(p))
}

/// Whether `options` keep this run to itself, so it never forwards: a
/// scripted session (`--script`, `VIX_SCRIPT`) or an isolated user folder
/// (`--config-dir`, `VIX_CONFIG_DIR`; T1037).
#[must_use]
pub fn isolated(options: &crate::cli::Options) -> bool {
    options.script.is_some() || options.config_dir.is_some()
}

/// Forward this invocation when it was started in a Vix terminal and can
/// be (not [`isolated`], and [`forwardable`]): on success this ends the process (status 0, or 1 when `--wait` saw
/// the editor quit first); otherwise it returns and Vix starts normally.
pub fn forward_or_continue(cli: &Cli) {
    #[cfg(all(unix, feature = "terminal"))]
    {
        let (wait, new_window) = flags_from(std::env::args_os());
        let socket = std::env::var_os(vix_terminal::forward::ENV_SOCKET);
        let Some(socket) = socket.filter(|s| !s.is_empty()) else {
            return;
        };
        let options =
            crate::cli::try_parse_options_from(std::env::args_os(), |n| std::env::var_os(n));
        if new_window || options.is_ok_and(|(_, o)| isolated(&o)) || !forwardable(cli) {
            return;
        }
        if let Some(locale) = &cli.locale {
            rust_i18n::set_locale(locale);
        }
        let Ok(cwd) = std::env::current_dir() else {
            return;
        };
        match unix::forward(std::path::Path::new(&socket), cli, &cwd, wait) {
            unix::Outcome::StartHere => {}
            unix::Outcome::Done(code) => std::process::exit(code),
        }
    }
    #[cfg(not(all(unix, feature = "terminal")))]
    let _ = cli;
}

/// The socket side of [`forward_or_continue`].
#[cfg(all(unix, feature = "terminal"))]
pub(crate) mod unix {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use vix_terminal::forward::{Client, FileTarget, ForwardError, Message, WaitError};

    use crate::cli::Cli;

    /// How long the owning Vix has to answer: its main loop handles the
    /// request on its next pass, at most half a second away when idle.
    pub(crate) const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

    /// What `vix` does after trying to forward.
    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum Outcome {
        /// Not forwarded: start a Vix here.
        StartHere,
        /// Forwarded: exit with this status.
        Done(i32),
    }

    /// The request for `cli`'s paths, resolved against `cwd`: an existing
    /// folder is added to the workspace; a file may end in `:LINE[:COL]`
    /// when the name as given does not exist. `None` for a path that is
    /// not UTF-8 (the protocol is JSON).
    pub(crate) fn request(cli: &Cli, cwd: &Path, wait: bool) -> Option<Message> {
        let mut files = Vec::new();
        let mut folders = Vec::new();
        for arg in &cli.files {
            let text = arg.to_str()?;
            let given = cwd.join(arg);
            if given.is_dir() {
                folders.push(canonical(given));
                continue;
            }
            let (path, target) = if given.exists() {
                (given, None)
            } else {
                let (path, target) = crate::palette::parse_path_target(text);
                (cwd.join(path), target)
            };
            let (line, col) = target.map_or((None, None), |(l, c)| (Some(l), Some(c)));
            files.push(FileTarget::new(canonical(path), line, col));
        }
        Some(Message::Open {
            files,
            folders,
            wait,
        })
    }

    /// `path` without `.`/`..` and symlinks when it exists, else as given.
    fn canonical(path: PathBuf) -> PathBuf {
        dunce::canonicalize(&path).unwrap_or(path)
    }

    /// Send `cli`'s paths to the Vix at `socket`, report on stderr, and with
    /// `wait` block until their tabs close.
    pub(crate) fn forward(socket: &Path, cli: &Cli, cwd: &Path, wait: bool) -> Outcome {
        let Some(request) = request(cli, cwd, wait) else {
            return Outcome::StartHere;
        };
        let count = cli.files.len();
        match Client::open(socket, &request, REPLY_TIMEOUT) {
            Ok((client, Message::Ok { pid, root, .. })) => {
                eprintln!(
                    "{}",
                    t!(
                        "msg.forward_sent",
                        count = count,
                        root = root.display(),
                        pid = pid
                    )
                );
                if !wait {
                    return Outcome::Done(0);
                }
                eprintln!("{}", t!("msg.forward_waiting"));
                match client.wait() {
                    Ok(()) => Outcome::Done(0),
                    Err(WaitError::Quit | WaitError::Disconnected) => {
                        eprintln!("{}", t!("msg.forward_editor_quit"));
                        Outcome::Done(1)
                    }
                    Err(_) => Outcome::Done(1),
                }
            }
            Err(ForwardError::Refused(why)) => {
                eprintln!("{}", t!("msg.forward_refused", error = why));
                Outcome::StartHere
            }
            Ok(_) | Err(_) => Outcome::StartHere,
        }
    }
}

#[cfg(test)]
mod tests;
