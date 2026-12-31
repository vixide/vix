//! Only a regular `.editorconfig` is read (T1142). Here because it runs
//! `mkfifo`, and `tui/tests/spawn_sites.rs` keeps child processes out of
//! `src/`.
#![cfg(unix)]

use vix_editorconfig::{Resolved, end_of_line, resolve};

#[test]
fn a_pipe_named_editorconfig_does_not_block() {
    let dir = std::env::temp_dir().join(format!("vix-ec-fifo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the directory");
    let made = std::process::Command::new("mkfifo")
        .arg(dir.join(".editorconfig"))
        .status()
        .expect("run mkfifo");
    assert!(made.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let target = dir.join("a.txt");
    std::thread::spawn(move || {
        let _ = tx.send((resolve(&target), end_of_line(&target)));
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(2));
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(got.expect("resolve returned"), (Resolved::default(), None));
}
