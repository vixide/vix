use std::path::PathBuf;

use super::*;
use crate::settings::Settings;
use vix_authority::remote::RemoteTarget;

fn app_in(tag: &str) -> (App, PathBuf) {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-history-sweep-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(dir.clone(), Settings::default());
    app.local_history_root = Some(dir.join("history"));
    (app, dir)
}

#[test]
fn a_remote_file_has_history_of_its_own() {
    let (mut app, dir) = app_in("remote");
    let path = dir.join("a.txt");
    app.take_local_history_snapshot(&path, "local\n");
    app.adopt_remote(RemoteTarget::parse("ssh://me@box/srv").unwrap());
    app.take_local_history_snapshot(&path, "remote\n");
    let store = vix_undo_store::local_history::LocalHistory::at(dir.join("history"));
    let local = store.list(&path);
    assert_eq!(local.len(), 1);
    assert_eq!(store.read(&path, local[0].id).unwrap(), "local\n");
    let remote = app.history_key(&path);
    assert_ne!(remote, path);
    assert_eq!(store.list(&remote).len(), 1);
}

#[test]
fn a_sweep_runs_off_the_ui_thread_and_says_what_it_removed() {
    let (mut app, dir) = app_in("report");
    let old = dir.join("history").join(format!("{:064}", 7));
    std::fs::create_dir_all(&old).unwrap();
    // Taken a millisecond after 1970.
    std::fs::write(old.join("1.snap"), "text").unwrap();
    app.sweep_history_in(dir.join("undo"), dir.join("history"));
    for _ in 0..500 {
        app.poll_history_sweep();
        if app.history_sweep.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!old.exists());
    let said = app.messages.items.last().unwrap().text.clone();
    assert!(said.contains('1'), "{said}");
}
