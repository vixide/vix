//! The `file://` URIs a server names files with, and back to paths.

use std::path::{Path, PathBuf};

/// Build a `file://` URI from a filesystem path, percent-encoding each segment.
///
/// On Windows a verbatim path (`\\?\C:\…`, what `canonicalize` returns)
/// becomes `file:///C:/…` ([`vix_lsp_core::uri`], T772).
#[must_use]
pub fn path_to_uri(path: &Path) -> String {
    vix_lsp_core::uri::file_uri_native(path)
}

/// Turn a `file://` URI back into a filesystem path (percent-decoded).
///
/// On Windows `file:///C:/…` becomes `C:\…`, canonicalized when the file
/// exists so it matches the (verbatim) paths of open tabs; a path with no
/// drive, such as a remote POSIX path, is kept as it is. A URI that is not
/// `file://` or does not decode is returned as its text.
#[must_use]
pub fn uri_to_path(uri: &str) -> PathBuf {
    let Some(path) = vix_lsp_core::uri::uri_path_native(uri) else {
        return PathBuf::from(uri.strip_prefix("file://").unwrap_or(uri));
    };
    if cfg!(windows) && path.has_root() && path.is_absolute() {
        return dunce::canonicalize(&path).unwrap_or(path);
    }
    path
}
