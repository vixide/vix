//! Writing one bundle entry back to its file.

use std::path::Path;

use crate::{EntryOutcome, destination_for};

/// Narrow `path` to owner-only permissions (`0o600`) on Unix, matching
/// `Settings::save` so an imported `config.toml` is not left group/world
/// readable.
fn restrict_to_owner(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Write one already-sanitized entry to its destination.
///
/// An existing destination is first copied to `<file>.bak` (replacing any older
/// `.bak`); if that copy fails nothing is written and the outcome is
/// [`EntryOutcome::Skipped`]. The write is atomic (T1145). Failure to create the
/// parent directory is ignored here because the following write then fails and
/// reports [`EntryOutcome::Skipped`].
pub(crate) fn apply_one(name: &str, content: &str) -> EntryOutcome {
    let Some(dest) = destination_for(name) else {
        return EntryOutcome::Skipped;
    };
    let backed_up = dest.exists();
    if backed_up && std::fs::copy(&dest, dest.with_extension(append_bak(&dest))).is_err() {
        return EntryOutcome::Skipped;
    }
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if vix_fileops::write_atomic(&dest, content.as_bytes()).is_err() {
        return EntryOutcome::Skipped;
    }
    if name == "config.toml" {
        restrict_to_owner(&dest);
    }
    if backed_up {
        EntryOutcome::WrittenAfterBackup
    } else {
        EntryOutcome::Written
    }
}

/// `dest`'s current extension with `.bak` appended, e.g. `toml` ->
/// `toml.bak` -- so `with_extension` produces `config.toml.bak`, not
/// `config.bak` (which would collide across different entries that share
/// a stem).
pub(crate) fn append_bak(dest: &Path) -> String {
    match dest.extension().and_then(|e| e.to_str()) {
        Some(ext) => format!("{ext}.bak"),
        None => "bak".to_string(),
    }
}
