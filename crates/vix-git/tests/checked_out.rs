//! T1082: a file's stored versions as a checkout would write them, and
//! staging back through the clean side, in throwaway repositories with real
//! filters. No network; fixture commands ignore the developer's git config.
#![cfg(all(feature = "process", unix))] // the filters are shell commands
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use vix_git::{BlobAt, CheckedOut, FilterBlock, Filters, checked_out_blob, stage_bytes};

fn fixture_git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// ROT13: a filter whose two sides are the same command, so a text cleaned
/// twice is easy to see.
const ROT13: &str = "tr a-zA-Z n-za-mN-ZA-M";

/// A repository with `attributes`, the `rot` filter and `files` committed.
fn repo(tag: &str, attributes: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-co-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    fixture_git(&dir, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Vix Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.autocrlf", "false"),
        ("filter.rot.clean", ROT13),
        ("filter.rot.smudge", ROT13),
    ] {
        fixture_git(&dir, &["config", k, v]);
    }
    fs::write(dir.join(".gitattributes"), attributes).unwrap();
    for (name, body) in files {
        fs::write(dir.join(name), body).unwrap();
    }
    fixture_git(&dir, &["add", "-A"]);
    fixture_git(&dir, &["commit", "-q", "-m", "seed"]);
    dir
}

fn bytes(text: &[u8]) -> CheckedOut {
    CheckedOut::Bytes(text.to_vec())
}

fn blocked(filter: &str, why: FilterBlock) -> CheckedOut {
    CheckedOut::Blocked {
        filter: filter.to_string(),
        why,
    }
}

/// The reproduction: the stored text is scrambled, the checked-out one is the
/// file's, and staging a spliced copy of it leaves the other lines alone.
#[test]
fn a_filtered_file_reads_and_stages_as_the_working_file() {
    let dir = repo("rot", "*.r filter=rot\n", &[("a.r", b"one\ntwo\nthree\n")]);
    assert_eq!(
        vix_git::head_blob(&dir, "a.r").as_deref(),
        Some("bar\ngjb\nguerr\n"),
        "the stored form"
    );
    for at in [
        BlobAt::Head,
        BlobAt::Index,
        BlobAt::Stage(0),
        BlobAt::Rev("main"),
    ] {
        assert_eq!(
            checked_out_blob(&dir, "a.r", at, Filters::Run),
            bytes(b"one\ntwo\nthree\n"),
            "{at:?}"
        );
    }
    stage_bytes(&dir, "a.r", b"ONE\ntwo\nthree\n").unwrap();
    assert_eq!(
        fixture_git(&dir, &["cat-file", "--filters", ":a.r"]),
        b"ONE\ntwo\nthree\n"
    );
    assert_eq!(
        vix_git::index_blob(&dir, "a.r").unwrap(),
        "BAR\ngjb\nguerr\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Without trust no filter command runs, whatever the driver is called and
/// even for a file git does not have yet; other files are read as usual.
#[test]
fn an_untrusted_workspace_runs_no_filter() {
    let dir = repo(
        "untrusted",
        "*.r filter=rot\n*.u filter=unspecified\n*.n filter=nothing\n*.crlf text eol=crlf\n",
        &[
            ("a.r", b"one\n"),
            ("a.u", b"one\n"),
            ("a.n", b"one\n"),
            ("a.crlf", b"one\r\n"),
            ("a.txt", b"one\n"),
        ],
    );
    let ran = dir.join("ran");
    let spy = format!("touch '{}'; cat", ran.display());
    for key in [
        "filter.rot.clean",
        "filter.rot.smudge",
        "filter.unspecified.smudge",
    ] {
        fixture_git(&dir, &["config", key, &spy]);
    }
    let read = |name| checked_out_blob(&dir, name, BlobAt::Head, Filters::Refuse);
    assert_eq!(read("a.r"), blocked("rot", FilterBlock::NotAllowed));
    assert_eq!(read("new.r"), blocked("rot", FilterBlock::NotAllowed));
    assert_eq!(read("a.u"), blocked("unspecified", FilterBlock::NotAllowed));
    assert_eq!(read("a.n"), bytes(b"one\n"), "no such driver is configured");
    assert_eq!(read("a.crlf"), bytes(b"one\r\n"));
    assert_eq!(read("a.txt"), bytes(b"one\n"));
    assert_eq!(read("new.txt"), CheckedOut::Missing);
    assert!(!ran.exists(), "a filter command ran");
    // The spy does run once the workspace is trusted.
    let _ = checked_out_blob(&dir, "a.r", BlobAt::Head, Filters::Run);
    assert!(ran.exists());
    let _ = fs::remove_dir_all(&dir);
}

/// Git hides a filter's failure and prints the stored bytes; Vix must not
/// take those for the file. A filter that only talks on stderr is fine.
#[test]
fn a_failing_filter_gives_no_text() {
    let dir = repo(
        "failing",
        "*.r filter=rot\n",
        &[("a.r", b"one\n"), ("a.txt", b"x\n")],
    );
    let read = || checked_out_blob(&dir, "a.r", BlobAt::Head, Filters::Run);
    let smudge = |command: &str| {
        fixture_git(&dir, &["config", "filter.rot.smudge", command]);
    };
    smudge("exit 3");
    assert_eq!(read(), blocked("rot", FilterBlock::Failed));
    smudge("vix-no-such-program");
    assert_eq!(read(), blocked("rot", FilterBlock::Failed));
    fixture_git(&dir, &["config", "filter.rot.required", "true"]);
    assert_eq!(read(), blocked("rot", FilterBlock::Failed));
    assert_eq!(
        checked_out_blob(&dir, "new.r", BlobAt::Head, Filters::Run),
        CheckedOut::Missing
    );
    smudge(&format!("echo noise >&2; {ROT13}"));
    assert_eq!(read(), bytes(b"one\n"));
    let _ = fs::remove_dir_all(&dir);
}

/// A filter with only a clean side (notebook output strippers) has nothing
/// that can fail on checkout.
#[test]
fn a_clean_only_filter_reads_the_stored_text() {
    let dir = repo("cleanonly", "*.s filter=strip\n", &[("a.s", b"one\n")]);
    fixture_git(&dir, &["config", "filter.strip.clean", "tr -d x"]);
    assert_eq!(
        checked_out_blob(&dir, "a.s", BlobAt::Head, Filters::Run),
        bytes(b"one\n")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A Git LFS pointer is not the file. git-lfs is asked not to download, and
/// prints the pointer when the content is not on this machine.
#[test]
fn an_lfs_file_that_is_not_here_is_not_downloaded() {
    const POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1\noid sha256:ab\nsize 3\n";
    let dir = repo("lfs", "*.bin filter=large\n", &[("a.bin", POINTER)]);
    let read = || checked_out_blob(&dir, "a.bin", BlobAt::Head, Filters::Run);
    // Without git-lfs set up the working file is the pointer too. (The driver
    // is not called `lfs`: this machine may have the real one.)
    assert_eq!(read(), bytes(POINTER));
    let log = dir.join("skip");
    let stand_in = format!("echo \"$GIT_LFS_SKIP_SMUDGE\" > '{}'; cat", log.display());
    fixture_git(&dir, &["config", "filter.large.smudge", &stand_in]);
    assert_eq!(read(), blocked("large", FilterBlock::NotDownloaded));
    assert_eq!(fs::read_to_string(&log).unwrap(), "1\n");
    let _ = fs::remove_dir_all(&dir);
}

/// Line ends and `working-tree-encoding` come out as the working file has
/// them, and go back in the same way.
#[test]
fn line_ends_and_encoding_are_the_working_files() {
    let utf16 = b"\xff\xfeo\0n\0\n\0";
    let dir = repo(
        "eol",
        "*.crlf text eol=crlf\n*.u16 text working-tree-encoding=UTF-16LE-BOM\n",
        &[("a.crlf", b"one\r\ntwo\r\n"), ("a.u16", utf16)],
    );
    let read = |name, at| checked_out_blob(&dir, name, at, Filters::Run);
    assert_eq!(vix_git::head_blob(&dir, "a.crlf").unwrap(), "one\ntwo\n");
    assert_eq!(read("a.crlf", BlobAt::Head), bytes(b"one\r\ntwo\r\n"));
    assert_eq!(read("a.u16", BlobAt::Head), bytes(utf16));
    assert!(vix_git::stored_without_crlf(&dir, "a.crlf", BlobAt::Head));
    assert!(!vix_git::stored_without_crlf(&dir, "nope", BlobAt::Head));

    stage_bytes(&dir, "a.crlf", b"ONE\r\ntwo\r\n").unwrap();
    assert_eq!(vix_git::index_blob(&dir, "a.crlf").unwrap(), "ONE\ntwo\n");
    let changed = b"\xff\xfeO\0n\0\n\0";
    stage_bytes(&dir, "a.u16", changed).unwrap();
    assert_eq!(vix_git::index_blob(&dir, "a.u16").unwrap(), "On\n");
    assert_eq!(read("a.u16", BlobAt::Index), bytes(changed));
    let _ = fs::remove_dir_all(&dir);
}
