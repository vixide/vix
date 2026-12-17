//! Opening files in the Vix that owns the terminal (T1048).
//!
//! Every terminal Vix starts carries [`ENV_SOCKET`] naming an owner-only
//! Unix socket of that Vix. A `vix` started in the terminal sends its file
//! and folder arguments there as one [`Message::Open`] line and gets one
//! reply ([`Message::Ok`] or [`Message::Err`]); with `wait` the connection
//! stays open until every forwarded tab is closed ([`Message::Closed`]) or
//! the editor quits ([`Message::Quit`], or the connection just ends).
//!
//! The protocol is line-delimited JSON, every line carrying `"v"`
//! ([`VERSION`]); [`decode`] refuses another version, an over-long line
//! ([`MAX_LINE`]) and an `open` that is empty, too large ([`MAX_PATHS`])
//! or names a relative path. The socket half ([`Server`], [`Client`]) is
//! Unix only; on Windows nothing is forwarded and `vix` starts normally.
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

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[cfg(unix)]
mod socket;
#[cfg(unix)]
pub use socket::{Client, Connection, ForwardError, Request, Server, WaitError};

/// The environment variable naming the socket of the Vix that owns a
/// terminal; set only in Vix's own terminals.
pub const ENV_SOCKET: &str = "VIX_FORWARD_SOCKET";

/// The protocol version every line carries as `"v"`.
pub const VERSION: u64 = 1;

/// The longest line, in bytes, either side reads.
pub const MAX_LINE: usize = 64 << 10;

/// The most files and folders one `open` may name.
pub const MAX_PATHS: usize = 256;

/// A file to open, at an optional 1-based line and column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FileTarget {
    /// Absolute path of the file.
    pub path: PathBuf,
    /// 1-based line to put the cursor on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// 1-based column on that line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<usize>,
}

impl FileTarget {
    /// `path` at `line` and `col` (both 1-based, when given).
    #[must_use]
    pub fn new(path: PathBuf, line: Option<usize>, col: Option<usize>) -> FileTarget {
        FileTarget { path, line, col }
    }
}

/// One line of the protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Message {
    /// Client to Vix: open `files`, add `folders` to the workspace, and with
    /// `wait` say [`Message::Closed`] once every file's tab is closed.
    Open {
        /// Files to open, in order; the last is focused.
        #[serde(default)]
        files: Vec<FileTarget>,
        /// Folders to add to the workspace.
        #[serde(default)]
        folders: Vec<PathBuf>,
        /// Keep the connection until the tabs are closed.
        #[serde(default)]
        wait: bool,
    },
    /// Vix to client: done, by the Vix with this process id and workspace root.
    Ok {
        /// The receiving Vix's process id.
        pid: u32,
        /// The receiving Vix's workspace root.
        root: PathBuf,
    },
    /// Vix to client: refused, and why.
    Err {
        /// Why (English, for the client's message).
        message: String,
    },
    /// Vix to a waiting client: every forwarded tab has been closed.
    Closed,
    /// Vix to a waiting client: the editor is quitting with tabs still open.
    Quit,
}

/// Why a line is not a valid message.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProtocolError {
    /// Longer than [`MAX_LINE`].
    TooLong,
    /// Not a JSON message of this protocol.
    Malformed(String),
    /// Another protocol version.
    Version(u64),
    /// A well-formed message whose content is not allowed.
    Invalid(&'static str),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtocolError::TooLong => write!(f, "message longer than {MAX_LINE} bytes"),
            ProtocolError::Malformed(e) => write!(f, "malformed message: {e}"),
            ProtocolError::Version(v) => {
                write!(
                    f,
                    "protocol version {v} is not supported (this Vix speaks {VERSION})"
                )
            }
            ProtocolError::Invalid(why) => write!(f, "invalid request: {why}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// `message` as one protocol line, without its line break.
#[must_use]
pub fn encode(message: &Message) -> String {
    let mut value = serde_json::to_value(message).unwrap_or(serde_json::Value::Null);
    if let Some(map) = value.as_object_mut() {
        map.insert("v".into(), VERSION.into());
    }
    value.to_string()
}

/// Parse and check one protocol line (a trailing line break is allowed).
///
/// # Errors
/// A [`ProtocolError`] for a line too long, not JSON, of another version, or
/// (for [`Message::Open`]) with content [`validate`] refuses.
///
/// # Examples
///
/// ```
/// use vix_terminal::forward::{decode, encode, Message};
/// assert_eq!(decode(&encode(&Message::Closed)), Ok(Message::Closed));
/// assert!(decode(r#"{"v":99,"type":"closed"}"#).is_err());
/// ```
pub fn decode(line: &str) -> Result<Message, ProtocolError> {
    if line.len() > MAX_LINE {
        return Err(ProtocolError::TooLong);
    }
    let mut value: serde_json::Value = serde_json::from_str(line.trim_end())
        .map_err(|e| ProtocolError::Malformed(e.to_string()))?;
    let map = value
        .as_object_mut()
        .ok_or_else(|| ProtocolError::Malformed("not an object".into()))?;
    let version = map.remove("v").and_then(|v| v.as_u64()).unwrap_or(0);
    if version != VERSION {
        return Err(ProtocolError::Version(version));
    }
    let message: Message =
        serde_json::from_value(value).map_err(|e| ProtocolError::Malformed(e.to_string()))?;
    validate(&message)?;
    Ok(message)
}

/// Check an [`Message::Open`]: at least one and at most [`MAX_PATHS`] paths,
/// each absolute and free of NUL, lines and columns at least 1. Other
/// messages are always valid.
///
/// # Errors
/// [`ProtocolError::Invalid`] naming the first rule broken.
pub fn validate(message: &Message) -> Result<(), ProtocolError> {
    let Message::Open { files, folders, .. } = message else {
        return Ok(());
    };
    let count = crate::add_or(files.len(), folders.len(), usize::MAX);
    if count == 0 {
        return Err(ProtocolError::Invalid("nothing to open"));
    }
    if count > MAX_PATHS {
        return Err(ProtocolError::Invalid("too many paths"));
    }
    let paths = files.iter().map(|f| &f.path).chain(folders);
    for path in paths {
        if !path.is_absolute() {
            return Err(ProtocolError::Invalid("a path is not absolute"));
        }
        if path.as_os_str().as_encoded_bytes().contains(&0) {
            return Err(ProtocolError::Invalid("a path contains NUL"));
        }
    }
    if files
        .iter()
        .any(|f| f.line == Some(0) || f.col == Some(0) || (f.col.is_some() && f.line.is_none()))
    {
        return Err(ProtocolError::Invalid("lines and columns start at 1"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
