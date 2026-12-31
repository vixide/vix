//! A repository supplies these files, so each may be something other than a
//! regular file (T1142). Here because it runs `mkfifo`, and
//! `tui/tests/spawn_sites.rs` keeps child processes out of `src/`.

use vix_tasks::cmake::{
    CmakeSettings, PRESETS_FILE, USER_PRESETS_FILE, list_tests, load_presets, load_settings,
    project_file,
};

#[test]
fn a_pipe_in_place_of_a_project_file_does_not_block() {
    let root = std::env::temp_dir().join(format!("vix-cmake-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".vix")).unwrap();
    for path in [
        root.join(PRESETS_FILE),
        root.join(USER_PRESETS_FILE),
        root.join("CTestTestfile.cmake"),
        project_file(&root),
    ] {
        let made = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap();
        assert!(made.success());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let dir = root.clone();
    std::thread::spawn(move || {
        let _ = tx.send((load_settings(&dir), load_presets(&dir), list_tests(&dir)));
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(2));
    std::fs::remove_dir_all(&root).ok();
    let (settings, presets, tests) = got.expect("the reads returned");
    assert_eq!(settings, CmakeSettings::default());
    assert_eq!(presets.unwrap(), []);
    assert_eq!(tests, Vec::<String>::new());
}
