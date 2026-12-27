//! T1118 (a save never silently overwrites a changed file) and T1119 (the
//! change poll knows Vix's own writes and notices a deletion).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use vix_edit_plan::{Change, EditPlan, FileOp};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::cov4::{app_at, app_with, temp};
use crate::app::edit_plan::PlanMode;
use crate::app::{App, AppFlags, ConfirmKind};
use crate::settings::{AutoSave, Settings};

/// Set `path`'s modification time.
fn set_time(path: &Path, time: SystemTime) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// A second in the past, so a later write is certainly a different time.
fn long_ago() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

/// Write `text` to `name` in `dir`, with an old modification time.
fn old_file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    set_time(&path, long_ago());
    path
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Type `text` at the start of the active buffer.
fn type_text(app: &mut App, text: &str) {
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    assert!(app.editor.insert_str(text, area));
    app.editor.active_tab_mut().unwrap().dirty = true;
}

/// Open `path`, look at the disk once, and type into the buffer.
fn open_and_type(app: &mut App, path: &Path) {
    app.open_path(path, false);
    app.check_file_changes();
    type_text(app, "mine ");
}

fn dirty(app: &App) -> bool {
    app.editor.active_tab().unwrap().dirty
}

fn asked(app: &App) -> Option<ConfirmKind> {
    app.confirm.as_ref().map(|c| c.kind)
}

/// How many messages name `path`.
fn messages_about(app: &App, path: &Path) -> usize {
    let name = path.file_name().unwrap().to_str().unwrap();
    app.messages
        .items
        .iter()
        .filter(|m| m.text.contains(name))
        .count()
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn auto_app(dir: &Path, mode: AutoSave) -> App {
    let mut settings = Settings::default();
    settings.editor_behavior.auto_save = mode;
    app_with(dir, settings)
}

// ----- T1118 ---------------------------------------------------------------

#[test]
fn a_local_save_of_a_changed_file_asks_first() {
    let dir = temp("t1118-ask");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir);
    open_and_type(&mut app, &a);
    fs::write(&a, "theirs, longer\n").unwrap();

    app.run_action("file.save");
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert_eq!(read(&a), "theirs, longer\n");
    app.confirm_key(key(KeyCode::Esc));
    assert!(app.confirm.is_none() && dirty(&app));

    app.run_action("file.save");
    app.confirm_key(key(KeyCode::Char('c')));
    assert!(app.diff_view.is_some(), "compare opens the diff");
    app.diff_view = None;

    app.run_action("file.save");
    app.confirm_key(key(KeyCode::Char('o')));
    assert_eq!(read(&a), "mine one\n");
    assert!(!dirty(&app));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_change_in_the_same_second_with_the_same_length_is_seen() {
    let dir = temp("t1118-subsecond");
    let a = dir.join("a.txt");
    fs::write(&a, "one\n").unwrap();
    set_time(&a, long_ago() + Duration::from_millis(100));
    let mut app = app_at(&dir);
    open_and_type(&mut app, &a);
    fs::write(&a, "two\n").unwrap();
    set_time(&a, long_ago() + Duration::from_millis(600));

    app.run_action("file.save");
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert_eq!(read(&a), "two\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_touched_but_not_changed_does_not_ask() {
    let dir = temp("t1118-touch");
    let a = old_file(&dir, "a.txt", "one\r\n");
    let mut app = app_at(&dir);
    open_and_type(&mut app, &a);
    set_time(&a, long_ago() + Duration::from_secs(90));

    app.check_file_changes();
    assert_eq!(messages_about(&app, &a), 0, "nothing changed");
    set_time(&a, long_ago() + Duration::from_secs(180));
    app.run_action("file.save");
    assert_eq!(asked(&app), None);
    assert_eq!(read(&a), "mine one\r\n");
    assert!(!dirty(&app));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_interval_auto_save_leaves_a_changed_file_and_says_so_once() {
    let dir = temp("t1118-auto");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = auto_app(&dir, AutoSave::Interval);
    open_and_type(&mut app, &a);
    fs::write(&a, "from a checkout\n").unwrap();

    app.poll_auto_save();
    assert_eq!(read(&a), "from a checkout\n");
    assert!(dirty(&app));
    assert_eq!(asked(&app), None, "nobody asked for this save");
    assert_eq!(messages_about(&app, &a), 1);

    app.last_auto_save = None;
    app.poll_auto_save();
    assert_eq!(read(&a), "from a checkout\n");
    assert_eq!(messages_about(&app, &a), 1, "said once");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_focus_lost_auto_save_skips_the_changed_file_and_saves_the_rest() {
    let dir = temp("t1118-focus");
    let a = old_file(&dir, "a.txt", "one\n");
    let b = old_file(&dir, "b.txt", "two\n");
    let mut app = auto_app(&dir, AutoSave::FocusLost);
    open_and_type(&mut app, &a);
    open_and_type(&mut app, &b);
    fs::write(&a, "from a checkout\n").unwrap();

    app.on_focus_lost();
    assert_eq!(read(&a), "from a checkout\n");
    assert_eq!(read(&b), "mine two\n");
    assert_eq!(asked(&app), None);
    assert!(app.editor.tabs.iter().any(|t| t.dirty));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_all_names_the_changed_file_it_skipped() {
    let dir = temp("t1118-all");
    let a = old_file(&dir, "alpha.txt", "one\n");
    let b = old_file(&dir, "beta.txt", "two\n");
    let mut app = app_at(&dir);
    open_and_type(&mut app, &a);
    open_and_type(&mut app, &b);
    fs::write(&a, "theirs, longer\n").unwrap();

    app.run_action("file.save_all");
    assert_eq!(read(&a), "theirs, longer\n");
    assert_eq!(read(&b), "mine two\n");
    assert!(app.status.contains("alpha.txt"), "{}", app.status);
    assert!(!app.status.contains("beta.txt"), "{}", app.status);
    assert_eq!(asked(&app), None);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_reload_that_was_refused_does_not_accept_the_new_version() {
    let dir = temp("t1118-refused");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    app.editor.max_text_bytes = 8;
    fs::write(&a, "far too large to read again\n").unwrap();
    app.check_file_changes();

    type_text(&mut app, "mine ");
    app.run_action("file.save");
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert_eq!(read(&a), "far too large to read again\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_table_editor_save_of_a_changed_file_asks_on_top_of_it() {
    let dir = temp("t1118-table");
    let a = old_file(&dir, "a.csv", "a,b\n1,2\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    app.run_action("tools.edit_table");
    fs::write(&a, "a,b\n3,4\n5,6\n").unwrap();

    app.on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert_eq!(read(&a), "a,b\n3,4\n5,6\n");
    // The question is in front: Esc answers it, not the table editor.
    app.on_key(key(KeyCode::Esc));
    assert!(app.confirm.is_none(), "the question was answered");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_byte_editor_does_not_overwrite_a_changed_file_without_saying() {
    let dir = temp("t1118-bytes");
    let a = dir.join("a.bin");
    fs::write(&a, [0u8, 1, 2, 3]).unwrap();
    let mut app = app_at(&dir);
    app.open_binary_file(&a);
    fs::write(&a, [9u8, 9, 9, 9, 9]).unwrap();

    app.save_edit_bytes();
    assert_eq!(fs::read(&a).unwrap(), [9u8, 9, 9, 9, 9]);
    assert_eq!(messages_about(&app, &a), 1);
    // Asked again after the warning, it writes.
    app.save_edit_bytes();
    assert_eq!(fs::read(&a).unwrap(), [0u8, 1, 2, 3]);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn vix_own_rewrites_do_not_ask() {
    let dir = temp("t1118-own");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    fs::write(&a, "reverted to this\n").unwrap();
    app.run_action("file.revert");
    type_text(&mut app, "mine ");
    app.run_action("file.save");
    assert_eq!(asked(&app), None);
    assert_eq!(read(&a), "mine reverted to this\n");
    fs::remove_dir_all(&dir).ok();
}

// ----- T1119 ---------------------------------------------------------------

#[test]
fn saving_and_typing_at_once_raises_no_warning() {
    let dir = temp("t1119-own");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir);
    open_and_type(&mut app, &a);
    app.run_action("file.save");
    type_text(&mut app, "more ");

    app.check_file_changes();
    assert_eq!(messages_about(&app, &a), 0, "Vix wrote that itself");
    app.run_action("file.save");
    assert_eq!(asked(&app), None);
    assert_eq!(read(&a), "mine more one\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_deleted_file_marks_its_tab_warns_once_and_quitting_asks() {
    let dir = temp("t1119-delete");
    let a = old_file(&dir, "a.txt", "only copy\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    let title = app.editor.active_tab().unwrap().title();
    fs::remove_file(&a).unwrap();

    app.check_file_changes();
    app.check_file_changes();
    assert!(dirty(&app));
    assert_ne!(app.editor.active_tab().unwrap().title(), title);
    assert_eq!(messages_about(&app, &a), 1, "warned once");
    app.run_action("file.quit");
    assert!(app.unsaved.is_some());
    assert!(!app.flags.contains(AppFlags::SHOULD_QUIT));
    // Saving from the question writes the file again, and quits.
    app.on_key(key(KeyCode::Char('s')));
    assert_eq!(read(&a), "only copy\n");
    assert!(app.flags.contains(AppFlags::SHOULD_QUIT));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn closing_or_quitting_right_after_a_deletion_asks() {
    let dir = temp("t1119-now");
    let a = old_file(&dir, "a.txt", "only copy\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    fs::remove_file(&a).unwrap();
    // No poll in between.
    app.run_action("file.close");
    assert!(app.unsaved.is_some(), "close asks");
    app.unsaved = None;
    app.run_action("file.quit");
    assert!(app.unsaved.is_some(), "quit asks");
    assert!(!app.flags.contains(AppFlags::SHOULD_QUIT));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_that_returns_unchanged_clears_the_mark() {
    let dir = temp("t1119-return");
    let a = old_file(&dir, "a.txt", "kept\n");
    let away = dir.join("away.txt");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    let title = app.editor.active_tab().unwrap().title();
    fs::rename(&a, &away).unwrap();
    app.check_file_changes();
    assert!(dirty(&app), "moved away");

    fs::rename(&away, &a).unwrap();
    app.check_file_changes();
    assert!(!dirty(&app));
    assert_eq!(app.editor.active_tab().unwrap().title(), title);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_that_returns_changed_is_reloaded() {
    let dir = temp("t1119-changed");
    let a = old_file(&dir, "a.txt", "before\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    fs::remove_file(&a).unwrap();
    app.check_file_changes();
    fs::write(&a, "after, and longer\n").unwrap();
    app.check_file_changes();
    assert!(!dirty(&app));
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "after, and longer\n"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn auto_save_does_not_bring_a_deleted_file_back() {
    let dir = temp("t1119-auto");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = auto_app(&dir, AutoSave::Interval);
    open_and_type(&mut app, &a);
    fs::remove_file(&a).unwrap();

    app.poll_auto_save();
    app.check_file_changes();
    app.last_auto_save = None;
    app.poll_auto_save();
    assert!(!a.exists());
    assert!(dirty(&app));
    assert_eq!(messages_about(&app, &a), 1);
    app.run_action("file.save_all");
    assert!(!a.exists(), "Save All names it instead");
    // Asking for this file by itself writes it.
    app.run_action("file.save");
    assert_eq!(read(&a), "mine one\n");
    assert!(!dirty(&app));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_with_encoding_keeps_the_choice_while_it_asks() {
    let dir = temp("t1118-encoding");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    fs::write(&a, "theirs, longer\n").unwrap();
    let latin = vix_encoding::TextEncoding::from_label("windows-1252").unwrap();

    app.save_with_encoding(latin);
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert!(dirty(&app));
    assert_eq!(app.editor.active_tab().unwrap().encoding, latin);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn saving_from_the_quit_question_asks_before_overwriting_and_stays() {
    let dir = temp("t1118-quit");
    let a = old_file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir);
    open_and_type(&mut app, &a);
    fs::write(&a, "theirs, longer\n").unwrap();

    app.run_action("file.quit");
    app.on_key(key(KeyCode::Char('s')));
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert_eq!(read(&a), "theirs, longer\n");
    assert!(!app.flags.contains(AppFlags::SHOULD_QUIT));
    assert!(dirty(&app));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn replace_in_files_then_save_does_not_ask() {
    let dir = temp("t1118-replace");
    let a = old_file(&dir, "a.txt", "beta\n");
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.check_file_changes();
    let plan: EditPlan = std::iter::once(FileOp::edit(
        a.clone(),
        None,
        Change::Whole("a longer gamma\n".into()),
    ))
    .collect();
    let (out, _) = app.apply_plan(&plan, PlanMode::Review);
    assert!(out.skipped().next().is_none(), "{out:?}");

    app.check_file_changes();
    assert_eq!(messages_about(&app, &a), 0, "Vix wrote that itself");
    type_text(&mut app, "mine ");
    app.run_action("file.save");
    assert_eq!(asked(&app), None);
    assert_eq!(read(&a), "mine a longer gamma\n");
    fs::remove_dir_all(&dir).ok();
}

/// T1118 with T1120: a table save asks before overwriting a changed file,
/// and the overwrite is still the table's exact text.
#[test]
fn a_table_save_of_a_changed_file_asks_and_stays_exact() {
    let dir = temp("t1118-table");
    let path = old_file(&dir, "t.csv", "a;b \r\n-5;2");
    let mut app = app_at(&dir);
    app.open_path(&path, false);
    app.check_file_changes();
    app.run_action("tools.edit_table");
    fs::write(&path, "theirs;1\r\n").unwrap();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Char('9')));
    app.on_key(key(KeyCode::Enter));
    app.on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert_eq!(asked(&app), Some(ConfirmKind::SaveConflict));
    assert_eq!(read(&path), "theirs;1\r\n");
    app.on_key(key(KeyCode::Char('o')));
    assert_eq!(read(&path), "a;b \r\n-59;2");
    let _ = fs::remove_dir_all(&dir);
}
