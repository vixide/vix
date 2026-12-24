//! T1087: the git runs Vix makes unasked start no program that the repository's
//! own configuration names, and do when the caller allows it. Every planted
//! command only creates a marker file. Throwaway repositories, no network;
//! fixture commands ignore the developer's git config.
#![cfg(all(feature = "process", unix))] // the planted programs are shell commands
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use vix_git::{
    BlobAt, Filters, IndexRefresh, PathScope, REFRESH_MIN_RACY_ENTRIES, blame_line,
    blame_line_with, checked_out_blob, is_dirty, status, status_in, status_with,
};

fn fixture_git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

/// A repository whose configuration plants commands, and the marker they make.
struct Planted {
    base: PathBuf,
    dir: PathBuf,
    marker: PathBuf,
}

impl Drop for Planted {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

impl Planted {
    /// `a.txt` and `b.txt` committed, `a.txt` with a `filter` and a `diff`
    /// driver called `x`, then changed without changing its size.
    fn new(tag: &str) -> Self {
        let base = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-guarded-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let base = base.canonicalize().unwrap();
        let dir = base.join("repo");
        init(&dir);
        let marker = base.join("ran");
        Self { base, dir, marker }
    }

    /// A command that leaves the marker and passes its input on.
    fn command(&self) -> String {
        format!("touch '{}'; cat", self.marker.display())
    }

    fn config(&self, key: &str, value: &str) {
        fixture_git(&self.dir, &["config", key, value]);
    }

    /// Whether a planted command ran since the last call.
    fn ran(&self) -> bool {
        fs::remove_file(&self.marker).is_ok()
    }
}

fn init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fixture_git(dir, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Vix Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        fixture_git(dir, &["config", k, v]);
    }
    fs::write(dir.join(".gitattributes"), "a.txt filter=x diff=x\n").unwrap();
    fs::write(dir.join("a.txt"), "hello\n").unwrap();
    fs::write(dir.join("b.txt"), "other\n").unwrap();
    fixture_git(dir, &["add", "-A"]);
    fixture_git(dir, &["commit", "-q", "-m", "seed"]);
    fs::write(dir.join("a.txt"), "hallo\n").unwrap();
}

fn paths(rows: &[vix_git::FileStatus]) -> Vec<&str> {
    rows.iter().map(|r| r.path.as_str()).collect()
}

#[test]
fn a_status_runs_no_filter_unless_allowed() {
    let p = Planted::new("status");
    for key in ["filter.x.clean", "filter.x.process"] {
        p.config(key, &p.command());
        p.config("filter.x.required", "true");
        assert_eq!(paths(&status(&p.dir)), ["a.txt"]);
        assert!(is_dirty(&p.dir));
        let scope = PathScope::dir(".");
        let _ = status_in(&p.dir, &scope);
        assert!(!p.ran(), "{key}");
        fixture_git(&p.dir, &["config", "--unset", key]);
    }
    p.config("filter.x.clean", &p.command());
    let rows = status_with(&p.dir, &PathScope::Repository, Filters::Run);
    assert_eq!(paths(&rows), ["a.txt"]);
    assert!(
        p.ran(),
        "the fixture works, and a trusted workspace runs it"
    );
}

#[test]
fn a_filter_that_cannot_be_switched_off_stops_the_status() {
    let p = Planted::new("equals");
    fs::write(p.dir.join(".gitattributes"), "a.txt filter=x=y\n").unwrap();
    p.config("filter.x=y.clean", &p.command());
    assert_eq!(paths(&status(&p.dir)), [""; 0]);
    assert!(blame_line(&p.dir, "b.txt", 1, None).is_none());
    assert!(!p.ran());
}

#[test]
fn a_blame_runs_no_filter_and_no_textconv_unless_allowed() {
    let p = Planted::new("blame");
    p.config("filter.x.clean", &p.command());
    p.config("diff.x.textconv", &p.command());
    for contents in [None, Some("hello\nmore\n")] {
        assert!(blame_line(&p.dir, "a.txt", 1, contents).is_some());
        assert!(!p.ran(), "{contents:?}");
        assert!(blame_line_with(&p.dir, "a.txt", 1, contents, Filters::Run).is_some());
        assert!(p.ran(), "{contents:?}");
    }
}

/// A submodule brings a configuration of its own, which the names switched off
/// in the outer repository say nothing about.
#[test]
fn a_status_does_not_look_inside_a_submodule() {
    let p = Planted::new("submodule");
    let sub = p.dir.join("sub");
    init(&sub);
    fixture_git(&p.dir, &["add", "sub"]);
    fixture_git(&p.dir, &["commit", "-q", "-m", "sub"]);
    fixture_git(&sub, &["config", "filter.x.clean", &p.command()]);
    // Its own setting must not bring the look back.
    p.config("submodule.sub.ignore", "none");
    fs::write(
        p.dir.join(".gitmodules"),
        "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n",
    )
    .unwrap();
    let _ = status(&p.dir);
    assert!(!p.ran());
    let _ = status_with(&p.dir, &PathScope::Repository, Filters::Run);
    assert!(p.ran(), "the fixture works");
}

/// The refresh of a racily clean index writes a copy of it, which git tells
/// `post-index-change` hooks about.
#[test]
fn the_index_refresh_runs_no_hook_and_no_filter() {
    let p = Planted::new("refresh");
    let then = SystemTime::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap();
    let at = |path: &Path| {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(then).unwrap();
    };
    for i in 0..REFRESH_MIN_RACY_ENTRIES.saturating_add(1) {
        fs::write(p.dir.join(format!("f{i}")), "x\n").unwrap();
        at(&p.dir.join(format!("f{i}")));
    }
    fixture_git(&p.dir, &["add", "-A"]);
    p.config("filter.x.clean", &p.command());
    p.config("hook.planted.event", "post-index-change");
    p.config("hook.planted.command", &p.command());
    let hook = p.dir.join(".git/hooks/post-index-change");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\n{}\n", p.command())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    at(&p.dir.join(".git/index"));
    let done = vix_git::refresh_racy_index(&p.dir);
    assert!(matches!(done, IndexRefresh::Written(_)), "{done:?}");
    assert!(!p.ran());
}

/// A repository can claim to be a partial clone with an object missing; git
/// would fetch it with a command the configuration names.
#[test]
fn a_missing_object_is_not_fetched() {
    let p = Planted::new("lazy");
    let object = |name: &str| {
        let id = fixture_git(&p.dir, &["rev-parse", name]);
        let (a, b) = id.split_at(2);
        p.dir.join(".git/objects").join(a).join(b)
    };
    let missing = [object("HEAD:a.txt"), object("HEAD^{tree}"), object("HEAD")];
    for (k, v) in [
        ("core.repositoryformatversion", "1"),
        ("extensions.partialClone", "origin"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.url", p.base.to_str().unwrap()),
        ("remote.origin.uploadpack", &p.command()),
    ] {
        p.config(k, v);
    }
    for path in missing {
        fs::remove_file(path).unwrap();
        let _ = checked_out_blob(&p.dir, "a.txt", BlobAt::Head, Filters::Refuse);
        let _ = status(&p.dir);
        let _ = blame_line(&p.dir, "a.txt", 1, None);
        let _ = vix_git::branch(&p.dir);
        let _ = vix_git::commit_count(&p.dir);
        let _ = vix_git::is_repo(&p.dir);
        // Git before 2.45 does not know the switch.
        assert!(!p.ran() || !knows_no_lazy_fetch());
    }
}

fn knows_no_lazy_fetch() -> bool {
    let version = fixture_git(Path::new("/"), &["version"]);
    let mut numbers = version
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse::<u32>().ok());
    (numbers.next().unwrap(), numbers.next().unwrap()) >= (2, 45)
}
