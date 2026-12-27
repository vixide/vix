//! How the SSH shell save treats the file it replaces (T1121, T1125),
//! against the fake `ssh` of [`crate::ssh`]: the real script runs in the
//! local `sh`. Nothing here contacts a real host.
#![cfg(all(unix, feature = "ssh"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::path::Path;

use vix_authority::ssh::quote::sh_quote;
use vix_authority::ssh::{SshAuthority, SshOptions, SshTarget};
use vix_authority::{Authority, RemoteSaveError};

use crate::ssh::{cleanup, control_dir, fake_ssh_with, scratch};

/// `path` as one shell word.
fn word(path: &Path) -> String {
    String::from_utf8(sh_quote(path.to_str().unwrap().as_bytes())).unwrap()
}

/// An authority whose "remote" runs `prelude` before each script.
fn with_prelude(dir: &Path, prelude: &str) -> SshAuthority {
    let target = SshTarget::parse("ssh://me@example.invalid/srv").unwrap();
    let options = SshOptions::default()
        .with_program(fake_ssh_with(dir, "/bin/sh", prelude))
        .with_control_dir(control_dir(dir));
    SshAuthority::with_options(target, options).unwrap()
}

/// The names in `dir` a save left behind.
fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("vix-save"))
        .collect()
}

#[test]
fn a_save_whose_upload_is_cut_short_leaves_the_target_unchanged() {
    // T1121: the link drops mid-upload, `cat` sees end of file and succeeds.
    let dir = scratch("cut");
    let cut = word(&dir.join("cut"));
    let auth = with_prelude(&dir, &format!("head -c 3 > {cut}; exec < {cut}"));
    let file = dir.join("file.txt");
    std::fs::write(&file, "the old contents\n").unwrap();
    let new = dir.join("new.txt");

    let seen = auth.metadata(&file).unwrap();
    for (what, saved) in [
        ("any", auth.write_atomic(&file, b"the new contents\n")),
        (
            "unchanged",
            auth.write_atomic_if_unchanged(&file, b"the new contents\n", Some(&seen)),
        ),
        (
            "new file",
            auth.write_atomic_if_unchanged(&new, b"the new contents\n", None),
        ),
    ] {
        let err = saved.expect_err(what);
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::UnexpectedEof,
            "{what}: {err}"
        );
        assert_eq!(
            RemoteSaveError::of(&err),
            Some(&RemoteSaveError::Incomplete),
            "{what}: {err}"
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "the old contents\n",
            "{what}"
        );
    }
    assert!(!new.exists(), "a cut upload must not create a file");
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    cleanup(&dir);
}

#[test]
fn a_save_of_nothing_and_of_a_large_file_pass_the_length_check() {
    // `wc -c` pads its count with blanks on BSD and macOS.
    let dir = scratch("length");
    let auth = with_prelude(&dir, "");
    let file = dir.join("file.txt");
    std::fs::write(&file, "x").unwrap();
    auth.write_atomic(&file, b"").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"");
    let big: Vec<u8> = (0..=u8::MAX).cycle().take(1 << 20).collect();
    auth.write_atomic(&file, &big).unwrap();
    assert!(std::fs::read(&file).unwrap() == big);
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    cleanup(&dir);
}
