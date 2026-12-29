use std::path::PathBuf;
use std::time::Duration;

use super::{Client, ForwardError, Server, WaitError};
use crate::forward::{FileTarget, Message};

/// A short private directory for one test's socket (socket paths are short).
fn dir(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("vft-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn open_request(wait: bool) -> Message {
    Message::Open {
        files: vec![FileTarget::new(
            std::env::temp_dir().join("x.rs"),
            Some(2),
            Some(1),
        )],
        folders: vec![],
        wait,
    }
}

/// Wait (bounded) for the server to hand over a request.
fn next_request(server: &Server) -> super::Request {
    for _ in 0..1000 {
        if let Some(request) = server.try_recv() {
            return request;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no request arrived");
}

const TIMEOUT: Duration = Duration::from_secs(20);

#[test]
fn the_socket_and_its_directory_are_owner_only_and_removed_on_drop() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dir("perm");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let server = Server::bind(&dir).unwrap();
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700, "an existing directory is made private");
    assert_eq!(mode(server.path()), 0o600);
    assert!(server.path().starts_with(&dir));
    let path = server.path().to_path_buf();
    drop(server);
    assert!(!path.exists(), "the socket goes with the server");
    // A stale socket of this process id is replaced.
    std::fs::write(&path, "stale").unwrap();
    let again = Server::bind(&dir).unwrap();
    assert_eq!(again.path(), path);
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_forwarded_request_is_answered_and_its_wait_ends_when_closed() {
    let dir = dir("fwd");
    let server = Server::bind(&dir).unwrap();
    let socket = server.path().to_path_buf();
    let client = std::thread::spawn(move || {
        let (client, reply) = Client::open(&socket, &open_request(true), TIMEOUT).unwrap();
        assert!(matches!(reply, Message::Ok { pid: 7, .. }), "{reply:?}");
        client.wait()
    });
    let mut request = next_request(&server);
    assert_eq!(request.message, open_request(true));
    request
        .connection
        .send(&Message::Ok {
            pid: 7,
            root: "/".into(),
        })
        .unwrap();
    request.connection.send(&Message::Closed).unwrap();
    assert_eq!(client.join().unwrap(), Ok(()));
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wait_fails_when_the_editor_quits_or_goes_away() {
    let dir = dir("quit");
    let server = Server::bind(&dir).unwrap();
    for (word, expected) in [
        (Some(Message::Quit), WaitError::Quit),
        (None, WaitError::Disconnected),
    ] {
        let socket = server.path().to_path_buf();
        let client = std::thread::spawn(move || {
            let (client, _) = Client::open(&socket, &open_request(true), TIMEOUT).unwrap();
            client.wait()
        });
        let mut request = next_request(&server);
        let ok = Message::Ok {
            pid: 1,
            root: "/".into(),
        };
        request.connection.send(&ok).unwrap();
        if let Some(word) = word {
            request.connection.send(&word).unwrap();
        }
        drop(request);
        assert_eq!(client.join().unwrap(), Err(expected));
    }
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bad_request_is_refused_by_the_server_itself() {
    let dir = dir("bad");
    let server = Server::bind(&dir).unwrap();
    let not_open = Client::open(server.path(), &Message::Closed, TIMEOUT);
    assert!(
        matches!(not_open, Err(ForwardError::Refused(_))),
        "{not_open:?}"
    );
    let relative = Message::Open {
        files: vec![FileTarget::new("rel.rs".into(), None, None)],
        folders: vec![],
        wait: false,
    };
    let refused = Client::open(server.path(), &relative, TIMEOUT);
    assert!(
        matches!(&refused, Err(ForwardError::Refused(why)) if why.contains("absolute")),
        "{refused:?}"
    );
    assert!(server.try_recv().is_none(), "nothing bad reaches the owner");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_or_dead_socket_is_unreachable() {
    let dir = dir("dead");
    std::fs::create_dir_all(&dir).unwrap();
    let missing = Client::open(&dir.join("none.sock"), &open_request(false), TIMEOUT);
    assert!(
        matches!(missing, Err(ForwardError::Unreachable(_))),
        "{missing:?}"
    );
    // A socket file nobody listens on any more: connection refused.
    let dead = dir.join("dead.sock");
    drop(std::os::unix::net::UnixListener::bind(&dead).unwrap());
    assert!(dead.exists());
    let refused = Client::open(&dead, &open_request(false), TIMEOUT);
    assert!(
        matches!(refused, Err(ForwardError::Unreachable(_))),
        "{refused:?}"
    );
    // A listener that never answers times out.
    let silent = dir.join("silent.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&silent).unwrap();
    let timed_out = Client::open(&silent, &open_request(false), Duration::from_millis(100));
    assert!(
        matches!(timed_out, Err(ForwardError::Unreachable(_))),
        "{timed_out:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_of_exactly_the_limit_is_read_and_one_byte_more_is_too_long() {
    let mut line = vec![b'x'; crate::forward::MAX_LINE - 1];
    line.push(b'\n');
    let read = super::read_line(&mut line.as_slice()).expect("at the limit");
    assert_eq!(read.len(), crate::forward::MAX_LINE);
    let mut long = vec![b'x'; crate::forward::MAX_LINE];
    long.push(b'\n');
    assert_eq!(
        super::read_line(&mut long.as_slice()),
        Err(crate::forward::ProtocolError::TooLong)
    );
}

#[test]
fn a_shared_directory_is_made_private_and_a_symlink_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let open = dir("shr");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
    super::prepare_dir(&open).unwrap();
    let mode = std::fs::metadata(&open).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let link = dir("link");
    std::os::unix::fs::symlink(&open, &link).unwrap();
    let err = super::prepare_dir(&link).expect_err("a symlink is not this user's directory");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(&open);
}

#[test]
fn forward_errors_say_why() {
    let unreachable = ForwardError::Unreachable(std::io::Error::other("gone"));
    assert_eq!(unreachable.to_string(), "no answer: gone");
    assert_eq!(ForwardError::Refused("busy".into()).to_string(), "busy");
}
