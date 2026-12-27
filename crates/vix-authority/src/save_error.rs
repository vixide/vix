//! [`RemoteSaveError`]: why a save on a remote machine did not go through.

use std::io;
use std::path::PathBuf;

/// Why a save on a remote machine did not go through (T1121, T1125), carried as
/// the *source* of an `io::Error` like [`crate::WriteConflict`], so a user interface
/// can say it in its own words; find it with [`RemoteSaveError::of`].
///
/// # Examples
/// ```
/// use vix_authority::RemoteSaveError;
/// let e = RemoteSaveError::Incomplete.into_io_error();
/// assert_eq!(RemoteSaveError::of(&e), Some(&RemoteSaveError::Incomplete));
/// assert_eq!(e.kind(), std::io::ErrorKind::UnexpectedEof);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RemoteSaveError {
    /// Fewer (or more) bytes arrived than were sent, as when the connection
    /// drops mid-upload: the file was not touched.
    Incomplete,
    /// The file has to be written over in place (to keep its hard links or
    /// owner, or because its directory cannot be written) and no recovery
    /// copy of it could be kept there first: the file was not touched.
    NoRecoveryCopy,
    /// Writing in place failed and the file was put back as it was.
    PutBack {
        /// What the other side said.
        reason: String,
    },
    /// Writing in place failed and so did putting the file back: its previous
    /// contents are in `copy`, on the other side.
    CopyKept {
        /// The recovery copy.
        copy: PathBuf,
        /// What the other side said.
        reason: String,
    },
}

impl std::fmt::Display for RemoteSaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Incomplete => {
                f.write_str("the upload was cut short, so the file was left unchanged")
            }
            Self::NoRecoveryCopy => f.write_str(
                "the file can only be written in place and no recovery copy could be kept, \
                 so it was left unchanged",
            ),
            Self::PutBack { reason } => write!(
                f,
                "writing in place failed, so the file was put back as it was: {reason}"
            ),
            Self::CopyKept { copy, reason } => write!(
                f,
                "writing in place failed; the previous contents are kept in {}: {reason}",
                copy.display()
            ),
        }
    }
}

impl std::error::Error for RemoteSaveError {}

impl RemoteSaveError {
    /// The `io::Error` carrying this failure.
    #[must_use]
    pub fn into_io_error(self) -> io::Error {
        let kind = match self {
            Self::Incomplete => io::ErrorKind::UnexpectedEof,
            Self::NoRecoveryCopy | Self::PutBack { .. } | Self::CopyKept { .. } => {
                io::ErrorKind::Other
            }
        };
        io::Error::new(kind, self)
    }

    /// The failure `e` carries, if it is one of these.
    #[must_use]
    pub fn of(e: &io::Error) -> Option<&Self> {
        e.get_ref().and_then(|inner| inner.downcast_ref::<Self>())
    }
}
