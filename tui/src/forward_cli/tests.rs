//! T1048: what `vix` forwards, and that it starts normally otherwise.

use clap::Parser as _;

use super::{flags_from, forwardable, isolated};
use crate::cli::Cli;

fn cli(args: &[&str]) -> Cli {
    Cli::parse_from(std::iter::once("vix").chain(args.iter().copied()))
}

#[test]
fn only_a_plain_open_of_paths_is_forwarded() {
    assert!(forwardable(&cli(&["a.rs"])));
    assert!(forwardable(&cli(&["a.rs:3:4", "lib"])));
    assert!(forwardable(&cli(&["-l", "fr", "a.rs"])));
    for args in [
        &[][..],
        &["-"],
        &["a.rs", "-"],
        &["--diff", "a", "b"],
        &["--tutor", "a.rs"],
        &["--doctor"],
        &["--mcp", "dir"],
        &["--remote-agent"],
        &["--version"],
        &["--export-settings", "x"],
        &["--import-settings", "x"],
        &["--plugin", "list"],
        &["ssh://host/src"],
        &["/ssh:host:/src"],
        &["docker://web/srv"],
    ] {
        assert!(!forwardable(&cli(args)), "{args:?}");
    }
}

#[test]
fn a_script_or_config_dir_run_is_isolated_and_never_forwarded() {
    let options = |args: &[&str], env: &[(&str, &str)]| {
        let env: Vec<(String, String)> = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        crate::cli::try_parse_options_from(
            std::iter::once("vix").chain(args.iter().copied()),
            |n| env.iter().find(|(k, _)| k == n).map(|(_, v)| v.into()),
        )
        .unwrap()
        .1
    };
    assert!(!isolated(&options(&["a.rs"], &[])));
    assert!(isolated(&options(&["--script", "s.script", "a.rs"], &[])));
    assert!(isolated(&options(&["--config-dir", "cfg", "a.rs"], &[])));
    assert!(isolated(&options(
        &["a.rs"],
        &[(crate::cli::SCRIPT_ENV, "s.script")]
    )));
    assert!(isolated(&options(
        &["a.rs"],
        &[(crate::cli::CONFIG_DIR_ENV, "cfg")]
    )));
    assert!(!isolated(&options(
        &["a.rs"],
        &[(crate::cli::CONFIG_DIR_ENV, "")]
    )));
}

#[test]
fn wait_and_new_window_are_flags_of_the_command() {
    assert_eq!(flags_from(["vix", "a.rs"]), (false, false));
    assert_eq!(flags_from(["vix", "--wait", "a.rs"]), (true, false));
    assert_eq!(flags_from(["vix", "--new-window", "a.rs"]), (false, true));
    assert_eq!(flags_from(["vix", "--bogus"]), (false, false));
    let (parsed, _) = crate::cli::try_parse_from(["vix", "--wait", "--new-window", "a"]).unwrap();
    assert_eq!(parsed.files.len(), 1, "the flags take no value");
}

#[cfg(all(unix, feature = "terminal"))]
mod socket {
    use std::path::{Path, PathBuf};

    use super::cli;
    use crate::forward_cli::unix::{Outcome, forward, request};
    use vix_terminal::forward::{FileTarget, Message};

    fn scratch(tag: &str) -> PathBuf {
        crate::app::cov4::temp(&format!("fwd-cli-{tag}"))
    }

    #[test]
    fn paths_resolve_against_the_shell_directory_with_their_line_and_column() {
        let cwd = scratch("req");
        std::fs::write(cwd.join("a.rs"), "").unwrap();
        std::fs::write(cwd.join("odd:7"), "").unwrap();
        std::fs::create_dir_all(cwd.join("lib")).unwrap();
        let got = request(&cli(&["a.rs:3:4", "lib", "odd:7", "new.txt:9"]), &cwd, true);
        assert_eq!(
            got,
            Some(Message::Open {
                files: vec![
                    FileTarget::new(cwd.join("a.rs"), Some(3), Some(4)),
                    FileTarget::new(cwd.join("odd:7"), None, None),
                    FileTarget::new(cwd.join("new.txt"), Some(9), Some(1)),
                ],
                folders: vec![cwd.join("lib")],
                wait: true,
            })
        );
    }

    #[test]
    fn a_missing_or_dead_socket_means_starting_here() {
        let dir = std::env::temp_dir().join(format!("vfc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cwd = scratch("dead");
        let args = cli(&["a.rs"]);
        assert_eq!(
            forward(&dir.join("gone.sock"), &args, &cwd, false),
            Outcome::StartHere
        );
        let dead = dir.join("dead.sock");
        drop(std::os::unix::net::UnixListener::bind(&dead).unwrap());
        assert_eq!(forward(&dead, &args, &cwd, true), Outcome::StartHere);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refusal_means_starting_here() {
        let dir = std::env::temp_dir().join(format!("vfr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server = vix_terminal::forward::Server::bind(&dir).unwrap();
        let socket = server.path().to_path_buf();
        let cwd = scratch("refused");
        // The owner refuses by closing the connection with an error.
        let owner = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                if let Some(mut request) = server.try_recv() {
                    request
                        .connection
                        .send(&Message::Err {
                            message: "busy".into(),
                        })
                        .unwrap();
                    return;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        assert_eq!(
            forward(Path::new(&socket), &cli(&["a.rs"]), &cwd, false),
            Outcome::StartHere
        );
        owner.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
