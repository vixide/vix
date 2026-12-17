//! T1048: the App's half of forwarding, against a real socket in a short
//! temp directory (never the user's runtime directory).

use std::path::Path;

use super::{editor_command, terminal_env};

#[test]
fn the_terminal_gets_the_socket_and_an_editor_only_where_the_user_chose_none() {
    let socket = Path::new("/run/vix/1.sock");
    let exe = Path::new("/opt/vix/bin/vix");
    let names = |env: &[(std::ffi::OsString, std::ffi::OsString)]| {
        env.iter()
            .map(|(k, v)| format!("{}={}", k.to_string_lossy(), v.to_string_lossy()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&terminal_env(socket, Some(exe), |_| false, || false)),
        [
            "VIX_FORWARD_SOCKET=/run/vix/1.sock",
            "EDITOR=/opt/vix/bin/vix --wait",
            "GIT_EDITOR=/opt/vix/bin/vix --wait",
        ]
    );
    // An EDITOR of the user's own is left alone, and so is git's.
    assert_eq!(
        names(&terminal_env(
            socket,
            Some(exe),
            |n| n == "EDITOR",
            || false
        )),
        ["VIX_FORWARD_SOCKET=/run/vix/1.sock"]
    );
    // VISUAL outranks EDITOR for git and most tools: neither is set.
    assert_eq!(
        names(&terminal_env(
            socket,
            Some(exe),
            |n| n == "VISUAL",
            || false
        ))
        .len(),
        1
    );
    // Only GIT_EDITOR set: EDITOR still comes from Vix, GIT_EDITOR does not.
    assert_eq!(
        names(&terminal_env(
            socket,
            Some(exe),
            |n| n == "GIT_EDITOR",
            || false
        )),
        [
            "VIX_FORWARD_SOCKET=/run/vix/1.sock",
            "EDITOR=/opt/vix/bin/vix --wait",
        ]
    );
    // git's core.editor outranks VISUAL and EDITOR: GIT_EDITOR is left to it.
    assert_eq!(
        names(&terminal_env(socket, Some(exe), |_| false, || true)),
        [
            "VIX_FORWARD_SOCKET=/run/vix/1.sock",
            "EDITOR=/opt/vix/bin/vix --wait",
        ]
    );
    // core.editor is not asked about when the environment already decided.
    let _ = terminal_env(socket, Some(exe), |n| n == "EDITOR", || unreachable!());
    assert_eq!(
        names(&terminal_env(socket, None, |_| false, || false)).len(),
        1
    );
}

#[test]
fn the_editor_command_quotes_the_path_only_when_it_must() {
    assert_eq!(
        editor_command(Path::new("/usr/local/bin/vix")).as_deref(),
        Some("/usr/local/bin/vix --wait")
    );
    assert_eq!(
        editor_command(Path::new("/Users/a b/it's/vix")).as_deref(),
        Some(r"'/Users/a b/it'\''s/vix' --wait")
    );
}

#[cfg(unix)]
mod socket {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use vix_terminal::forward::{Client, FileTarget, Message, WaitError};

    /// A short directory for the socket (socket paths are short).
    fn socket_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vfa-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// An App rooted in a fresh workspace whose socket goes in a short dir.
    fn app(tag: &str) -> (crate::app::App, PathBuf, PathBuf) {
        let root = temp(&format!("fwd-{tag}"));
        let mut app = app_at(&root);
        let dir = socket_dir(tag);
        app.forward.dir = Some(dir.clone());
        (app, root, dir)
    }

    /// The socket the App's terminals would name.
    fn socket_of(app: &mut crate::app::App) -> PathBuf {
        let env = app.forward_env();
        let (_, path) = env
            .iter()
            .find(|(k, _)| k == "VIX_FORWARD_SOCKET")
            .expect("the socket is exported");
        PathBuf::from(path)
    }

    /// Tick the App until `done` says so (bounded: the machine may be busy).
    fn poll_until(app: &mut crate::app::App, mut done: impl FnMut(&crate::app::App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done(app) {
            assert!(Instant::now() < deadline, "timed out");
            app.poll_forward();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(files: Vec<FileTarget>, folders: Vec<PathBuf>, wait: bool) -> Message {
        Message::Open {
            files,
            folders,
            wait,
        }
    }

    const TIMEOUT: Duration = Duration::from_secs(30);

    /// What a terminal gets when nothing is forwarded: an empty socket
    /// variable, so one inherited from an outer Vix is not passed on.
    fn empty_socket() -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        vec![("VIX_FORWARD_SOCKET".into(), std::ffi::OsString::new())]
    }

    #[test]
    fn forwarded_files_open_at_their_line_and_column_and_folders_join_the_workspace() {
        use std::os::unix::fs::PermissionsExt as _;
        let (mut app, root, dir) = app("open");
        std::fs::write(root.join("a.txt"), "one\ntwo-three\n").unwrap();
        std::fs::create_dir_all(root.join("lib")).unwrap();
        let other = temp("fwd-open-other");
        let socket = socket_of(&mut app);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&socket), 0o600);
        app.terminals.set_shown(true);
        let request = open(
            vec![FileTarget::new(root.join("a.txt"), Some(2), Some(3))],
            vec![other.clone()],
            false,
        );
        let client = std::thread::spawn(move || Client::open(&socket, &request, TIMEOUT));
        poll_until(&mut app, |_| client.is_finished());
        let (_, reply) = client.join().unwrap().unwrap();
        assert!(
            matches!(&reply, Message::Ok { pid, root: r, .. } if *pid == std::process::id() && *r == root),
            "{reply:?}"
        );
        let tab = app.editor.active_tab().unwrap();
        assert_eq!(tab.path.as_deref(), Some(root.join("a.txt").as_path()));
        assert_eq!(tab.editor.get_cursor(), 6, "line 2, column 3");
        assert!(app.workspace_folders.contains(&other));
        assert!(
            !app.terminals.is_visible(),
            "the terminal makes way for the file"
        );
        assert_eq!(app.forward_waiting(), 0);
        drop(app);
        assert!(!dir.join(format!("{}.sock", std::process::id())).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wait_ends_when_the_tab_closes_and_fails_when_the_editor_quits() {
        let (mut app, root, dir) = app("wait");
        std::fs::write(root.join("COMMIT_EDITMSG"), "msg\n").unwrap();
        std::fs::write(root.join("b.txt"), "b\n").unwrap();
        let socket = socket_of(&mut app);
        let target = |name: &str| vec![FileTarget::new(root.join(name), None, None)];

        let request = open(target("COMMIT_EDITMSG"), vec![], true);
        let path = socket.clone();
        let client = std::thread::spawn(move || {
            let (client, _) = Client::open(&path, &request, TIMEOUT).unwrap();
            client.wait()
        });
        poll_until(&mut app, |a| a.forward_waiting() == 1);
        assert!(app.status.contains('1'), "{}", app.status);
        app.poll_forward();
        assert!(!client.is_finished(), "still open: still waiting");
        app.editor.close_active();
        poll_until(&mut app, |_| client.is_finished());
        assert_eq!(client.join().unwrap(), Ok(()));
        assert_eq!(app.forward_waiting(), 0);

        // The editor quits with the tab still open: the client hears so.
        let request = open(target("b.txt"), vec![], true);
        let client = std::thread::spawn(move || {
            let (client, _) = Client::open(&socket, &request, TIMEOUT).unwrap();
            client.wait()
        });
        poll_until(&mut app, |a| a.forward_waiting() == 1);
        drop(app);
        assert_eq!(client.join().unwrap(), Err(WaitError::Quit));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wait_for_a_file_that_did_not_open_ends_at_once() {
        let (mut app, root, dir) = app("none");
        let socket = socket_of(&mut app);
        let request = open(
            vec![FileTarget::new(root.join("missing/x.txt"), None, None)],
            vec![],
            true,
        );
        let client = std::thread::spawn(move || {
            let (client, _) = Client::open(&socket, &request, TIMEOUT).unwrap();
            client.wait()
        });
        poll_until(&mut app, |_| client.is_finished());
        assert_eq!(client.join().unwrap(), Ok(()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_the_setting_off_no_socket_is_made_or_exported() {
        let (mut app, _root, dir) = app("off");
        app.settings.editor_behavior.terminal_forward = false;
        assert_eq!(app.forward_env(), empty_socket());
        assert!(!dir.exists(), "no socket directory either");
        app.poll_forward();
    }

    #[test]
    fn a_socket_that_cannot_be_made_is_reported_once_and_not_retried() {
        let (mut app, root, _dir) = app("bad");
        // A file where the directory should be.
        let blocker = root.join("not-a-dir");
        std::fs::write(&blocker, "").unwrap();
        app.forward.dir = Some(blocker);
        let before = app.messages.items.len();
        assert_eq!(app.forward_env(), empty_socket());
        assert_eq!(app.forward_env(), empty_socket());
        assert_eq!(app.messages.items.len(), before + 1);
    }
}
