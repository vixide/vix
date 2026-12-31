//! A repository supplies the environment files, so either may be something
//! other than a regular file (T1142). Here because it runs `mkfifo`, and
//! `tui/tests/spawn_sites.rs` keeps child processes out of `src/`.
#![cfg(unix)]

use vix_http_client::env::{ACTIVE_FILE, ENV_FILE, EnvError, load, read_active};

#[test]
fn a_pipe_in_place_of_an_environment_file_does_not_block() {
    let dir = std::env::temp_dir().join(format!("vix-http-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("work");
    std::fs::create_dir_all(root.join(".vix")).expect("create the directory");
    for name in [ENV_FILE, ACTIVE_FILE] {
        let made = std::process::Command::new("mkfifo")
            .arg(root.join(name))
            .status()
            .expect("run mkfifo");
        assert!(made.success());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send((load(&root), read_active(&root)));
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(2));
    std::fs::remove_dir_all(&dir).ok();
    let (envs, active) = got.expect("the reads returned");
    assert!(matches!(envs, Err(EnvError::Read(_))), "{envs:?}");
    assert_eq!(active, None);
}
