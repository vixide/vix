//! A server that rustup has for another toolchain (T1101).
//!
//! `~/.cargo/bin/rust-analyzer` is a rustup proxy: it runs the server of the
//! project's toolchain and fails when that toolchain has none, which a project
//! that pins its toolchain often meets. The server of the `stable` toolchain
//! then serves. It is started by its own path and without `RUSTUP_TOOLCHAIN`,
//! so the `cargo` it runs is still the project's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use crate::{Lsp, LspEvent, ServerConfig, ServerError, spawn, uri_to_path};

/// The toolchain asked when the project's own has no server.
const OTHER_TOOLCHAIN: &str = "stable";

/// How long rustup may take to answer before it counts as "none".
const LOOKUP_LIMIT: Duration = Duration::from_secs(10);

/// A question to rustup that is still open.
struct Lookup {
    /// The files that were open on the failed server.
    open: Vec<PathBuf>,
    /// The command that installs the server for the toolchain in use.
    install: String,
    asked: Instant,
    /// The server's path in the other toolchain, or `None`.
    answer: Receiver<Option<String>>,
}

/// Which languages run, or may soon run, another toolchain's server.
#[derive(Default)]
pub(crate) struct Fallback {
    looking: HashMap<String, Lookup>,
    /// Language id → the program started instead of the configured one.
    programs: HashMap<String, String>,
}

impl Fallback {
    /// Whether an answer from rustup is still due.
    pub(crate) fn looking(&self) -> bool {
        !self.looking.is_empty()
    }

    /// `config` with the program to start now; `None` while rustup is asked.
    pub(crate) fn command_for(&self, config: &ServerConfig) -> Option<ServerConfig> {
        if self.looking.contains_key(&config.language_id) {
            return None;
        }
        let mut config = config.clone();
        if let (Some(program), Some(first)) = (
            self.programs.get(&config.language_id),
            config.command.first_mut(),
        ) {
            first.clone_from(program);
        }
        Some(config)
    }

    /// Start over with the configured program, after a restart.
    pub(crate) fn forget(&mut self, lang: &str) {
        self.looking.remove(lang);
        self.programs.remove(lang);
    }
}

impl Lsp {
    /// Ask rustup for another toolchain's server if `lang`'s server just
    /// failed for want of one. False when it failed for another reason, or
    /// already is another toolchain's.
    pub(crate) fn look_for_fallback(
        &mut self,
        lang: &str,
        open_docs: &HashMap<String, i64>,
    ) -> bool {
        if self.fallback.programs.contains_key(lang) {
            return false;
        }
        let Some(install) = self.install_hint(lang) else {
            return false;
        };
        let program = self
            .configs
            .iter()
            .find(|c| c.language_id == lang)
            .and_then(|c| c.command.first().cloned())
            .unwrap_or_default();
        let root = self.folders.first().cloned();
        let (tx, answer) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(other_toolchains_program(&program, root.as_deref()));
        });
        let lookup = Lookup {
            open: open_docs.keys().map(|uri| uri_to_path(uri)).collect(),
            install,
            asked: Instant::now(),
            answer,
        };
        self.fallback.looking.insert(lang.to_string(), lookup);
        true
    }

    /// Act on rustup's answers: start the server found, or report that there
    /// is none.
    pub(crate) fn poll_fallback(&mut self, events: &mut Vec<LspEvent>) {
        let answered: Vec<(String, Option<String>)> = self
            .fallback
            .looking
            .iter()
            .filter_map(|(lang, lookup)| match lookup.answer.try_recv() {
                Ok(program) => Some((lang.clone(), program)),
                Err(TryRecvError::Empty) if lookup.asked.elapsed() < LOOKUP_LIMIT => None,
                Err(_) => Some((lang.clone(), None)),
            })
            .collect();
        for (lang, program) in answered {
            let Some(lookup) = self.fallback.looking.remove(&lang) else {
                continue;
            };
            if program.is_some_and(|p| self.start_fallback(&lang, p)) {
                events.push(LspEvent::ServerFromOtherToolchain {
                    language_id: lang,
                    toolchain: OTHER_TOOLCHAIN.to_string(),
                    install: lookup.install,
                });
                if !lookup.open.is_empty() {
                    events.push(LspEvent::ServerRestarted(lookup.open));
                }
            } else {
                self.mark_failed(&lang, ServerError::NotInstalled(lookup.install.clone()));
                events.push(LspEvent::ServerNotInstalled {
                    language_id: lang,
                    install: lookup.install,
                });
            }
        }
    }

    /// Start `program` as `lang`'s server. Whether it started.
    fn start_fallback(&mut self, lang: &str, program: String) -> bool {
        let Some(config) = self.configs.iter().find(|c| c.language_id == lang).cloned() else {
            return false;
        };
        self.fallback.programs.insert(lang.to_string(), program);
        let Some(config) = self.fallback.command_for(&config) else {
            return false;
        };
        let log = self.log_for(lang);
        let Some(server) = spawn(&config, &self.folder_pairs(), &log) else {
            self.fallback.programs.remove(lang);
            return false;
        };
        self.servers.insert(lang.to_string(), server);
        true
    }

    /// The install command for `lang`'s server if its stderr says its
    /// command is a rustup proxy for a missing component
    /// ([`missing_rustup_component`]).
    fn install_hint(&self, lang: &str) -> Option<String> {
        let program = self
            .configs
            .iter()
            .find(|c| c.language_id == lang)?
            .command
            .first()?
            .clone();
        let log = self.logs.get(lang)?;
        let lines = log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Only what the server printed since it was last restarted: it may
        // have been installed in between.
        let since = lines
            .iter()
            .rposition(|l| l.as_str() == "--- restarted ---")
            .unwrap_or(0);
        missing_rustup_component(lines.iter().skip(since).map(String::as_str), &program)
            .map(|component| format!("rustup component add {component}"))
    }
}

/// The path of `program`'s namesake in [`OTHER_TOOLCHAIN`], asked of the
/// rustup that `program` is a proxy of.
fn other_toolchains_program(program: &str, root: Option<&Path>) -> Option<String> {
    let program = Path::new(program);
    let name = program.file_stem()?.to_str()?;
    let rustup = match program.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join("rustup").to_str()?.to_string(),
        _ => "rustup".to_string(),
    };
    let args = ["which", "--toolchain", OTHER_TOOLCHAIN, name].map(String::from);
    let mut child = crate::start_process(&rustup, &args, root)?;
    drop(child.stdin.take());
    let output = child.wait_with_output().ok()?;
    let path = String::from_utf8(output.stdout).ok()?;
    let path = path.lines().next()?.trim();
    (output.status.success() && !path.is_empty()).then(|| path.to_string())
}

/// The rustup component `program` names, if `stderr` shows `program` is a
/// rustup proxy whose toolchain lacks it. rustup says either
/// `error: Unknown binary 'rust-analyzer' in official toolchain '…'` or
/// `error: 'rust-analyzer' is not installed for the toolchain '…'`; both
/// quote the binary's name.
fn missing_rustup_component<'a>(
    stderr: impl IntoIterator<Item = &'a str>,
    program: &str,
) -> Option<String> {
    let name = Path::new(program).file_stem()?.to_str()?;
    let unknown = format!("Unknown binary '{name}'");
    let missing = format!("'{name}' is not installed for the toolchain");
    stderr
        .into_iter()
        .any(|line| line.contains(&unknown) || line.contains(&missing))
        .then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rustup_proxy_without_its_component_is_recognised() {
        // rustup before 1.28 and after, verbatim.
        let old = [
            "error: Unknown binary 'rust-analyzer' in official toolchain 'stable-aarch64-apple-darwin'.",
        ];
        let new = [
            "error: 'rust-analyzer' is not installed for the toolchain 'stable-x86_64-unknown-linux-gnu'.",
            "To install, run `rustup component add rust-analyzer`",
        ];
        for log in [&old[..], &new[..]] {
            assert_eq!(
                missing_rustup_component(log.iter().copied(), "rust-analyzer"),
                Some("rust-analyzer".into())
            );
            assert_eq!(
                missing_rustup_component(log.iter().copied(), "/home/me/.cargo/bin/rust-analyzer"),
                Some("rust-analyzer".into())
            );
        }
        // Another program, or an ordinary crash, is not this.
        assert_eq!(missing_rustup_component(old.iter().copied(), "gopls"), None);
        assert_eq!(
            missing_rustup_component(
                ["thread 'main' panicked at src/main.rs:1:1"],
                "rust-analyzer"
            ),
            None
        );
    }

    #[cfg(all(unix, feature = "process"))]
    mod started {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        /// A stand-in cargo `bin` folder: `rust-analyzer` fails as rustup's
        /// proxy does, and `rustup` runs `which`.
        fn rig(name: &str, which: &str) -> (PathBuf, Lsp) {
            let dir = vix_fileops::user_dirs::temp_dir()
                .join(format!("vix-toolchain-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let script = |file: &str, body: &str| {
                let path = dir.join(file);
                std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            };
            script(
                "rust-analyzer",
                "echo \"error: Unknown binary 'rust-analyzer' in official toolchain '1.80'.\" >&2; exit 1",
            );
            script("rustup", &which.replace("DIR", dir.to_str().unwrap()));
            script(
                "stable-ra",
                "echo \"stable toolchain=[$RUSTUP_TOOLCHAIN]\" >&2; sleep 20",
            );
            let command = dir.join("rust-analyzer").to_str().unwrap().to_string();
            let config = ServerConfig {
                language_id: "rust".into(),
                command: vec![command],
                extensions: vec!["rs".into()],
            };
            let lsp = Lsp::new(true, vec![config], std::slice::from_ref(&dir));
            (dir, lsp)
        }

        /// Poll until `done`, or fail after 20 s.
        fn poll_until(lsp: &mut Lsp, done: impl Fn(&LspEvent) -> bool) -> Vec<LspEvent> {
            let start = Instant::now();
            let mut all = Vec::new();
            while start.elapsed() < Duration::from_secs(20) {
                all.extend(lsp.poll());
                if all.iter().any(&done) {
                    return all;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("the event never came");
        }

        #[test]
        fn a_pinned_toolchain_without_a_server_uses_stables() {
            let which =
                "[ \"$*\" = 'which --toolchain stable rust-analyzer' ] && echo DIR/stable-ra";
            let (dir, mut lsp) = rig("found", which);
            let file = dir.join("a.rs");
            lsp.did_open(&file, "fn main() {}");
            let events = poll_until(&mut lsp, |e| matches!(e, LspEvent::ServerRestarted(_)));
            assert!(events.iter().any(|e| matches!(
                e,
                LspEvent::ServerFromOtherToolchain { language_id, toolchain, install }
                    if language_id == "rust"
                        && toolchain == "stable"
                        && install == "rustup component add rust-analyzer"
            )));
            assert!(lsp.servers.contains_key("rust") && lsp.failed.is_empty());
            // RUSTUP_TOOLCHAIN is as Vix found it: unset, or set by the rustup
            // proxy that `cargo` is when it runs this test.
            let inherited = std::env::var("RUSTUP_TOOLCHAIN").unwrap_or_default();
            let started = format!("stable toolchain=[{inherited}]");
            let start = Instant::now();
            while !lsp.server_log(&file).contains(&started) {
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "{}",
                    lsp.server_log(&file)
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            // A restart asks the project's own toolchain first again.
            lsp.restart_language("rust");
            assert!(lsp.fallback.programs.is_empty());
            lsp.shutdown();
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn with_no_other_server_the_install_command_is_reported() {
            let (dir, mut lsp) = rig("none", "echo 'error: unknown binary' >&2; exit 1");
            lsp.did_open(&dir.join("a.rs"), "");
            let events = poll_until(&mut lsp, |e| {
                matches!(e, LspEvent::ServerNotInstalled { .. })
            });
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, LspEvent::ServerFromOtherToolchain { .. }))
            );
            assert!(lsp.failed.contains("rust") && !lsp.busy());
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn a_crash_of_the_other_server_is_an_ordinary_crash() {
            let (dir, mut lsp) = rig("crash", "exit 1");
            lsp.fallback.programs.insert("rust".into(), "x".into());
            crate::log_push(
                &lsp.log_for("rust"),
                "error: Unknown binary 'rust-analyzer' in official toolchain '1.80'.".into(),
            );
            assert!(!lsp.look_for_fallback("rust", &HashMap::new()));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
