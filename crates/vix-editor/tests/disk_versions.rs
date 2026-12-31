//! What a tab knows about its file on disk (T1118, T1119): `Tab::check_disk`,
//! the deletion mark, and the versions a save accepts.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use vix_editor::editor::{DiskState, Editor, Flags};

/// A fresh directory for one test.
fn scratch(tag: &str) -> io::Result<PathBuf> {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-editor-disk-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn set_time(path: &Path, secs: u64) -> io::Result<()> {
    let file = fs::OpenOptions::new().write(true).open(path)?;
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

/// What the active tab makes of the file now; `None` with no tab.
fn state(editor: &mut Editor, path: &Path) -> Option<DiskState> {
    let now = vix_authority::current().metadata(path).ok();
    Some(editor.active_tab_mut()?.check_disk(now.as_ref()))
}

/// An editor that checks for conflicts, with `text` open from disk.
fn opened(tag: &str, text: &[u8]) -> io::Result<(Editor, PathBuf)> {
    let path = scratch(tag)?.join("a.txt");
    fs::write(&path, text)?;
    set_time(&path, 1_000)?;
    let mut editor = Editor::new(Flags::CHECK_CONFLICTS, "    ".into());
    editor.open(&path, false)?;
    let path = editor
        .active_tab()
        .and_then(|t| t.path.clone())
        .unwrap_or(path);
    Ok((editor, path))
}

#[test]
fn a_tab_tells_same_touched_changed_and_missing_apart() {
    // A byte-order mark and CRLF: the recorded version is compared as bytes.
    let (mut editor, path) = opened("states", b"\xEF\xBB\xBFone\r\n").unwrap();
    assert_eq!(state(&mut editor, &path), Some(DiskState::Same));
    set_time(&path, 2_000).unwrap();
    assert_eq!(state(&mut editor, &path), Some(DiskState::Touched));
    assert_eq!(state(&mut editor, &path), Some(DiskState::Same), "recorded");
    fs::write(&path, b"\xEF\xBB\xBFtwo\r\n").unwrap();
    set_time(&path, 3_000).unwrap();
    assert_eq!(state(&mut editor, &path), Some(DiskState::Changed));
    assert_eq!(state(&mut editor, &path), Some(DiskState::Changed));
    fs::remove_file(&path).unwrap();
    assert_eq!(state(&mut editor, &path), Some(DiskState::Missing));
}

#[test]
fn a_tab_without_checking_tracks_nothing() {
    let path = scratch("untracked").unwrap().join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&path, false).unwrap();
    assert_eq!(state(&mut editor, &path), Some(DiskState::Untracked));
}

#[test]
fn the_deletion_mark_makes_the_tab_unsaved_until_the_file_is_back() {
    let (mut editor, _path) = opened("mark", b"one\n").unwrap();
    let tab = editor.active_tab_mut().unwrap();
    assert!(!tab.is_gone_from_disk());
    assert!(tab.mark_gone_from_disk());
    assert!(!tab.mark_gone_from_disk(), "news once");
    assert!(tab.dirty && tab.is_gone_from_disk());
    tab.mark_back_on_disk();
    assert!(!tab.dirty && !tab.is_gone_from_disk());
}

#[cfg(unix)]
#[test]
fn a_refused_reopen_keeps_the_recorded_version() {
    use std::os::unix::fs::PermissionsExt as _;
    use vix_editor::editor::SaveOptions;

    let (mut editor, path) = opened("reopen", b"one\n").unwrap();
    fs::write(&path, "theirs, longer\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let utf8 = editor.active_tab().unwrap().encoding;
    let refused = editor.reopen_active_with_encoding(utf8).is_err();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    // A superuser reads the file anyway: nothing to check then.
    if !refused {
        return;
    }
    let saved = editor.save_active(SaveOptions {
        trim_trailing_whitespace: false,
        ensure_final_newline: false,
    });
    assert!(saved.is_err_and(|e| vix_authority::WriteConflict::is(&e)));
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs, longer\n");
}
