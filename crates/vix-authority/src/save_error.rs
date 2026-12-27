//! [`RemoteSaveError`]: why a save on a remote machine did not go through.

use std::io;

/// Why a save on a remote machine did not go through (T1121), carried as
/// the *source* of an `io::Error` like [`WriteConflict`], so a user interface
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
}

impl std::fmt::Display for RemoteSaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Incomplete => {
                f.write_str("the upload was cut short, so the file was left unchanged")
            }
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
        };
        io::Error::new(kind, self)
    }

    /// The failure `e` carries, if it is one of these.
    #[must_use]
    pub fn of(e: &io::Error) -> Option<&Self> {
        e.get_ref().and_then(|inner| inner.downcast_ref::<Self>())
    }
}
