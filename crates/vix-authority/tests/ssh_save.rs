//! How the SSH shell save treats the file it replaces (T1121, T1125),
//! against the fake `ssh` of [`crate::ssh`]: the real script runs in the
//! local `sh`. Nothing here contacts a real host.
#![cfg(all(unix, feature = "ssh"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use vix_authority::ssh::quote::sh_quote;
use vix_authority::ssh::{SshAuthority, SshOptions, SshTarget};
use vix_authority::{Authority, RemoteSaveError};

use crate::script;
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
        ("write", auth.write(&file, b"the new contents\n")),
        ("write new", auth.write(&new, b"the new contents\n")),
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

/// An authority whose "remote" finds `dir/bin/<name>`, running `body`, ahead
/// of the real program.
fn with_tool(dir: &Path, name: &str, body: &str) -> SshAuthority {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    script::write(&bin.join(name), format!("#!/bin/sh\n{body}\n")).unwrap();
    with_prelude(dir, &format!("PATH={}:$PATH; export PATH", word(&bin)))
}

/// A remote whose `ls` says `path` belongs to another user.
fn not_the_owner_of(dir: &Path, path: &Path) -> SshAuthority {
    let body = format!(
        "[ \"$3\" = {} ] && {{ /bin/ls \"$@\" | awk '{{ $3 = $3 + 1; print }}'; exit; }}\n\
         exec /bin/ls \"$@\"",
        word(path)
    );
    with_tool(dir, "ls", &body)
}

/// The recovery directory of the "remote" (see [`fake_ssh_with`]).
fn recovery(dir: &Path) -> PathBuf {
    dir.join("state/vix/recovery")
}

/// The names in the recovery directory.
fn kept(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(recovery(dir)).map_or_default(|d| d.flatten().map(|e| e.path()).collect())
}

fn inode(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().ino()
}

fn contents(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_save_keeps_a_second_hard_link() {
    // T1125: a rename would leave the other name with the old contents.
    let dir = scratch("hardlink");
    let auth = with_prelude(&dir, "");
    let file = dir.join("file.txt");
    let other = dir.join("other name.txt");
    std::fs::write(&file, "old\n").unwrap();
    std::fs::hard_link(&file, &other).unwrap();
    let before = inode(&file);
    let seen = auth.metadata(&file).unwrap();
    auth.write_atomic_if_unchanged(&file, b"new\n", Some(&seen))
        .unwrap();
    assert_eq!(contents(&file), "new\n");
    assert_eq!(contents(&other), "new\n");
    assert_eq!(inode(&file), before);
    assert_eq!(inode(&other), before);
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    assert_eq!(kept(&dir), Vec::<PathBuf>::new(), "the copy is removed");
    cleanup(&dir);
}

#[test]
fn a_save_of_a_file_the_saver_does_not_own_writes_it_in_place() {
    // T1125: the renamed-in file would belong to the saver. A fake `ls`
    // plays the other owner, since a test cannot make a second user.
    let dir = scratch("owner");
    let file = dir.join("theirs.txt");
    std::fs::write(&file, "old\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o664)).unwrap();
    let auth = not_the_owner_of(&dir, &file);
    let before = inode(&file);
    auth.write_atomic(&file, b"new\n").unwrap();
    assert_eq!(contents(&file), "new\n");
    assert_eq!(inode(&file), before, "written in place");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o664);
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    assert_eq!(kept(&dir), Vec::<PathBuf>::new());
    cleanup(&dir);
}

#[test]
fn a_save_keeps_a_group_other_than_the_new_files() {
    // The same rule without a fake: a group of this user's that a new file
    // in the directory would not get.
    let dir = scratch("group");
    let auth = with_prelude(&dir, "");
    let file = dir.join("shared.txt");
    std::fs::write(&file, "old\n").unwrap();
    let gid = std::fs::metadata(&file).unwrap().gid();
    let out = std::process::Command::new("id").arg("-G").output().unwrap();
    let Some(second) = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .filter_map(|g| g.parse::<u32>().ok())
        .find(|&g| g != gid && std::os::unix::fs::chown(&file, None, Some(g)).is_ok())
    else {
        cleanup(&dir);
        return; // one group only
    };
    let before = inode(&file);
    auth.write_atomic(&file, b"new\n").unwrap();
    assert_eq!(contents(&file), "new\n");
    assert_eq!(std::fs::metadata(&file).unwrap().gid(), second);
    assert_eq!(inode(&file), before);
    cleanup(&dir);
}

#[test]
fn a_file_the_saver_neither_owns_nor_may_write_is_left_alone() {
    let dir = scratch("readonly");
    let file = dir.join("theirs.txt");
    std::fs::write(&file, "old\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&file).is_ok() {
        cleanup(&dir);
        return; // root may write it
    }
    let auth = not_the_owner_of(&dir, &file);
    let err = auth.write_atomic(&file, b"new\n").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
    assert_eq!(contents(&file), "old\n");
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    cleanup(&dir);
}

#[test]
fn a_cut_upload_never_reaches_a_file_written_in_place() {
    // T1121 for the in-place route: the upload is staged and checked first,
    // beside the file or, in a directory that cannot be written, in the
    // recovery directory.
    let dir = scratch("cut-in-place");
    let locked = dir.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    let linked = dir.join("linked.txt");
    let inside = locked.join("inside.txt");
    std::fs::write(&linked, "old linked\n").unwrap();
    std::fs::hard_link(&linked, dir.join("second.txt")).unwrap();
    std::fs::write(&inside, "old inside\n").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let cut = word(&dir.join("cut"));
    let auth = with_prelude(&dir, &format!("head -c 3 > {cut}; exec < {cut}"));
    for (file, old) in [(&linked, "old linked\n"), (&inside, "old inside\n")] {
        let err = auth
            .write_atomic(file, b"the new contents\n")
            .expect_err(old);
        assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof, "{err}");
        assert_eq!(contents(file), old);
    }
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    assert_eq!(kept(&dir), Vec::<PathBuf>::new());
    // Whole, both arrive.
    let whole = with_prelude(&dir, "");
    let before = inode(&inside);
    whole.write_atomic(&inside, b"new inside\n").unwrap();
    assert_eq!(contents(&inside), "new inside\n");
    assert_eq!(inode(&inside), before);
    assert_eq!(kept(&dir), Vec::<PathBuf>::new());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    cleanup(&dir);
}

/// A hard-linked file in a fresh directory, which a save writes in place.
fn linked_file(dir: &Path) -> PathBuf {
    let file = dir.join("file.txt");
    std::fs::write(&file, "old contents\n").unwrap();
    std::fs::hard_link(&file, dir.join("second.txt")).unwrap();
    file
}

#[test]
fn a_failed_in_place_write_puts_the_file_back() {
    let dir = scratch("put-back");
    let file = linked_file(&dir);
    // Copying the staged upload over the file fails part-way.
    let auth = with_tool(
        &dir,
        "cat",
        "case $1 in */.vix-save*) printf par; exit 1 ;; esac\nexec /bin/cat \"$@\"",
    );
    let err = auth.write_atomic(&file, b"new contents\n").unwrap_err();
    assert!(
        matches!(
            RemoteSaveError::of(&err),
            Some(RemoteSaveError::PutBack { .. })
        ),
        "{err}"
    );
    assert_eq!(contents(&file), "old contents\n", "{err}");
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    assert_eq!(kept(&dir), Vec::<PathBuf>::new());
    cleanup(&dir);
}

#[test]
fn a_file_that_cannot_be_put_back_is_kept_in_the_recovery_copy() {
    let dir = scratch("damaged");
    let file = linked_file(&dir);
    // Both the write and putting the original back fail.
    let auth = with_tool(
        &dir,
        "cat",
        "case $1 in */.vix-save*|*.vixcopy) printf par; exit 1 ;; esac\nexec /bin/cat \"$@\"",
    );
    let err = auth.write_atomic(&file, b"new contents\n").unwrap_err();
    let copies = kept(&dir);
    assert_eq!(copies.len(), 1, "{err}: {copies:?}");
    assert_eq!(contents(&copies[0]), "old contents\n");
    assert!(
        matches!(
            RemoteSaveError::of(&err),
            Some(RemoteSaveError::CopyKept { copy, .. }) if *copy == copies[0]
        ),
        "{err}"
    );
    // The copy is as private as the local recovery records.
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&copies[0]), 0o600);
    assert_eq!(mode(&recovery(&dir)), 0o700);
    cleanup(&dir);
}

#[test]
fn without_a_place_for_the_copy_nothing_is_written_in_place() {
    let dir = scratch("no-copy");
    let file = linked_file(&dir);
    // The state directory is a file: no recovery directory can be made.
    std::fs::write(dir.join("state"), "").unwrap();
    let auth = with_prelude(&dir, "");
    let err = auth.write_atomic(&file, b"new contents\n").unwrap_err();
    assert_eq!(
        RemoteSaveError::of(&err),
        Some(&RemoteSaveError::NoRecoveryCopy),
        "{err}"
    );
    assert_eq!(contents(&file), "old contents\n", "{err}");
    assert_eq!(leftovers(&dir), Vec::<String>::new());
    cleanup(&dir);
}
