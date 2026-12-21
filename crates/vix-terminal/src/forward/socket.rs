//! The Unix socket half of forwarding (T1048): [`Server`] in the Vix that
//! owns a terminal, [`Client`] in a `vix` started inside it.
//!
//! The server's accept thread reads and checks each request and hands it,
//! with its connection, to the owner over a channel; the owner (the App's
//! main loop) acts on it and replies. Nothing else crosses threads.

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

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::{MAX_LINE, Message, ProtocolError, decode, encode};

/// How long the server waits for a request line, and either side for a
/// write to go through.
const IO_TIMEOUT: Duration = Duration::from_secs(2);

/// A checked [`Message::Open`] and the connection to answer it on.
#[derive(Debug)]
#[non_exhaustive]
pub struct Request {
    /// The request (always [`Message::Open`]).
    pub message: Message,
    /// Where the replies go.
    pub connection: Connection,
}

/// One client's connection, for replies.
#[derive(Debug)]
pub struct Connection {
    /// The accepted socket.
    stream: UnixStream,
}

impl Connection {
    /// Send `message` as one line.
    ///
    /// # Errors
    /// The write's error (the client went away, or it timed out).
    pub fn send(&mut self, message: &Message) -> io::Result<()> {
        write_line(&mut self.stream, message)
    }
}

/// The listening socket of one Vix: `<dir>/<pid>.sock`, mode 0600, in a
/// directory of mode 0700 owned by this user. Dropping it stops listening
/// and removes the socket file.
#[derive(Debug)]
pub struct Server {
    /// The socket file.
    path: PathBuf,
    /// Checked requests from the accept thread.
    requests: mpsc::Receiver<Request>,
    /// Tells the accept thread to finish.
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Listen in `dir` (made, mode 0700, if missing), replacing a stale
    /// socket left by an earlier process with this one's id.
    ///
    /// # Errors
    /// `dir` cannot be made, belongs to another user, or the socket cannot
    /// be bound (a path too long for a socket among them).
    pub fn bind(dir: &Path) -> io::Result<Server> {
        prepare_dir(dir)?;
        let path = dir.join(format!("{}.sock", std::process::id()));
        // (Ignoring this error is equivalent under mutation: the bind below
        // then fails on the same path.)
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let (tx, requests) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("vix-forward".into())
            .spawn(move || accept_loop(&listener, &tx, &thread_stop))?;
        Ok(Server {
            path,
            requests,
            stop,
        })
    }

    /// The socket file, for [`super::ENV_SOCKET`].
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The next checked request, if one has arrived.
    #[must_use]
    pub fn try_recv(&self) -> Option<Request> {
        self.requests.try_recv().ok()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept thread so it sees `stop` and ends.
        drop(UnixStream::connect(&self.path));
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Make `dir` (mode 0700) and check that it is this user's and private.
fn prepare_dir(dir: &Path) -> io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not a directory of this user", dir.display()),
        ));
    }
    // (Mutating the mask only adds a chmod to 0700 that changes nothing.)
    if meta.mode() & 0o777 != 0o700 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Accept connections until told to stop or the owner is gone.
fn accept_loop(listener: &UnixListener, tx: &mpsc::Sender<Request>, stop: &AtomicBool) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            continue;
        };
        // Another user's process never gets an answer.
        if !same_user(&stream) {
            continue;
        }
        if let Some(request) = read_request(stream)
            && tx.send(request).is_err()
        {
            return;
        }
    }
}

/// Read and check one request; a bad one is answered with [`Message::Err`]
/// here and goes no further.
fn read_request(stream: UnixStream) -> Option<Request> {
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    let mut connection = Connection { stream };
    let checked =
        read_line(&mut BufReader::new(&connection.stream)).and_then(|line| match decode(&line)? {
            open @ Message::Open { .. } => Ok(open),
            _ => Err(ProtocolError::Invalid("expected an open request")),
        });
    match checked {
        Ok(message) => Some(Request {
            message,
            connection,
        }),
        Err(e) => {
            let _ = connection.send(&Message::Err {
                message: e.to_string(),
            });
            None
        }
    }
}

/// One line of at most [`MAX_LINE`] bytes from `reader`.
fn read_line(reader: &mut impl io::BufRead) -> Result<String, ProtocolError> {
    // One byte past the limit, so an over-long line is seen as one.
    let limit = u64::try_from(crate::add_or(MAX_LINE, 1, MAX_LINE)).unwrap_or(u64::MAX);
    let mut buf = Vec::new();
    reader
        .by_ref()
        .take(limit)
        .read_until(b'\n', &mut buf)
        .map_err(|e| ProtocolError::Malformed(e.to_string()))?;
    if buf.len() > MAX_LINE {
        return Err(ProtocolError::TooLong);
    }
    if buf.is_empty() {
        return Err(ProtocolError::Malformed("connection closed".into()));
    }
    String::from_utf8(buf).map_err(|e| ProtocolError::Malformed(e.to_string()))
}

/// Write `message` and a line break.
fn write_line(stream: &mut UnixStream, message: &Message) -> io::Result<()> {
    let mut line = encode(message);
    line.push('\n');
    stream.write_all(line.as_bytes())
}

/// Whether the process at the other end runs as this user: `SO_PEERCRED`
/// on Linux and Android, `getpeereid` on macOS and the BSDs. Elsewhere the
/// socket's 0600 mode and its 0700 directory are the only check.
///
/// Untested by mutation: refusing another user needs a second account.
fn same_user(stream: &UnixStream) -> bool {
    let me = nix::unistd::geteuid().as_raw();
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        nix::sys::socket::getsockopt(stream, nix::sys::socket::sockopt::PeerCredentials)
            .is_ok_and(|c| c.uid() == me)
    }
    #[cfg(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        nix::unistd::getpeereid(stream).is_ok_and(|(uid, _)| uid.as_raw() == me)
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    {
        let _ = (stream, me);
        true
    }
}

/// Why a request could not be forwarded.
#[derive(Debug)]
#[non_exhaustive]
pub enum ForwardError {
    /// Nothing answered in time (no socket, nobody listening, another
    /// user's socket, or no valid reply): start normally.
    Unreachable(io::Error),
    /// The Vix answered and refused, saying why.
    Refused(String),
}

impl std::fmt::Display for ForwardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ForwardError::Unreachable(e) => write!(f, "no answer: {e}"),
            ForwardError::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ForwardError {}

/// How a wait for the tabs to close ended other than with them closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WaitError {
    /// The editor said it is quitting.
    Quit,
    /// The connection ended without a word (the editor was killed).
    Disconnected,
}

/// A `vix` that forwarded its files and may wait for them.
#[derive(Debug)]
pub struct Client {
    /// The connection, buffered for reading replies.
    reader: BufReader<UnixStream>,
}

impl Client {
    /// Send `request` to the socket at `socket` and read the reply, waiting
    /// at most `timeout` for it: the [`Message::Ok`] and a client for
    /// [`Client::wait`].
    ///
    /// # Errors
    /// [`ForwardError::Unreachable`] when no Vix of this user answered in
    /// time; [`ForwardError::Refused`] when it answered with an error.
    pub fn open(
        socket: &Path,
        request: &Message,
        timeout: Duration,
    ) -> Result<(Client, Message), ForwardError> {
        let unreachable = ForwardError::Unreachable;
        let mut stream = UnixStream::connect(socket).map_err(unreachable)?;
        if !same_user(&stream) {
            return Err(unreachable(io::ErrorKind::PermissionDenied.into()));
        }
        stream
            .set_read_timeout(Some(timeout))
            .map_err(unreachable)?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(unreachable)?;
        write_line(&mut stream, request).map_err(unreachable)?;
        let mut reader = BufReader::new(stream);
        let invalid = |e: ProtocolError| unreachable(io::Error::new(io::ErrorKind::InvalidData, e));
        let reply = read_line(&mut reader)
            .and_then(|line| decode(&line))
            .map_err(invalid)?;
        match reply {
            Message::Ok { .. } => Ok((Client { reader }, reply)),
            Message::Err { message } => Err(ForwardError::Refused(message)),
            _ => Err(invalid(ProtocolError::Invalid("unexpected reply"))),
        }
    }

    /// Block until the editor says every forwarded tab is closed.
    ///
    /// # Errors
    /// [`WaitError::Quit`] when the editor quit first,
    /// [`WaitError::Disconnected`] when the connection ended.
    pub fn wait(mut self) -> Result<(), WaitError> {
        // macOS refuses the option (EINVAL) once the peer has closed; the
        // read below then still returns what it sent before closing.
        let _ = self.reader.get_ref().set_read_timeout(None);
        loop {
            let line = read_line(&mut self.reader).map_err(|_| WaitError::Disconnected)?;
            match decode(&line) {
                Ok(Message::Closed) => return Ok(()),
                Ok(Message::Quit) => return Err(WaitError::Quit),
                Ok(_) => {}
                Err(_) => return Err(WaitError::Disconnected),
            }
        }
    }
}

#[cfg(test)]
mod tests;
