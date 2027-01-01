//! `--version`, `-V`, `--help` and `-h` of the real `vix-egui` binary (T942,
//! `gui/spec/index.md`, "Version and help"): each prints what the terminal
//! `vix` prints, with this program's name, and exits with status 0 before
//! the login shell, settings, the display or a window, so these tests need no
//! display. The process gets a fresh, empty home and configuration folders
//! (removed afterwards) and no `DISPLAY` or `WAYLAND_DISPLAY`, and the
//! home must still be empty when it exits.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// The binary under test.
const BIN: &str = env!("CARGO_BIN_EXE_vix-egui");

/// The program name it prints.
const NAME: &str = "vix-egui";

/// A hang guard, not a timing check: a build that opened a window instead
/// would wait for input forever, so the test kills it and fails.
const HANG: Duration = Duration::from_mins(5);

/// `r`'s value, or a panic naming `what` failed.
fn ok<T, E: std::fmt::Debug>(r: Result<T, E>, what: &str) -> T {
    r.unwrap_or_else(|e| panic!("{what}: {e:?}"))
}

/// A fresh, empty folder for one run, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vix-egui-version-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        ok(
            std::fs::create_dir_all(dir.join("home")),
            "create the scratch home",
        );
        Self(dir)
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Everything under `dir`, for the "nothing written" check.
fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

/// Run the binary with `args` in a fresh home with no display, and require
/// that it left that home empty.
fn run(tag: &str, args: &[&str]) -> Output {
    let scratch = Scratch::new(tag);
    let out = run_in(&scratch, args);
    assert_eq!(
        entries(&scratch.home()),
        Vec::<PathBuf>::new(),
        "{NAME} {args:?} wrote into its home"
    );
    out
}

/// Run the binary with `args` in `scratch`'s home with no display. Its
/// configuration goes to `scratch`'s `user` folder.
fn run_in(scratch: &Scratch, args: &[&str]) -> Output {
    let home = scratch.home();
    let child = Command::new(BIN)
        .args(args)
        .current_dir(&home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("APPDATA", home.join("AppData"))
        .env("LOCALAPPDATA", home.join("LocalAppData"))
        .env("VIX_CONFIG_DIR", scratch.0.join("user"))
        // A debug build that goes on to its window panics instead of opening it.
        .env("VIX_EGUI_SYNTHETIC_PANIC", "it went on to open a window")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = ok(child, "start the binary");
    let start = Instant::now();
    while ok(child.try_wait(), "wait for the binary").is_none() {
        if start.elapsed() > HANG {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{NAME} {args:?} did not exit: did it open a window?");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    ok(child.wait_with_output(), "read its output")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn version_prints_the_name_and_version_and_exits() {
    let expected = format!("{NAME} {}\n", env!("CARGO_PKG_VERSION"));
    for (tag, flag) in [("long", "--version"), ("short", "-V")] {
        let out = run(tag, &[flag]);
        assert_eq!(out.status.code(), Some(0), "{flag}: {}", text(&out.stderr));
        assert_eq!(text(&out.stdout), expected, "{flag}");
        assert_eq!(text(&out.stderr), "", "{flag}");
    }
}

#[test]
fn version_json_is_the_terminal_form_with_this_name() {
    let out = run("json", &["--version", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let head = format!(
        r#"{{"name":"{NAME}","version":"{}","capabilities":["#,
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        stdout.starts_with(&head) && stdout.ends_with("]}\n"),
        "{stdout}"
    );
}

#[test]
fn help_prints_the_terminal_help_and_exits() {
    for (tag, flag) in [("help", "--help"), ("h", "-h")] {
        let out = run(tag, &[flag]);
        assert_eq!(out.status.code(), Some(0), "{flag}: {}", text(&out.stderr));
        let stdout = text(&out.stdout);
        assert!(stdout.starts_with("Vix: "), "{flag}: {stdout}");
        assert!(
            stdout.contains(&format!("Usage: {NAME}")),
            "{flag}: {stdout}"
        );
        assert!(stdout.contains("-V, --version"), "{flag}: {stdout}");
    }
}

#[test]
fn a_bad_argument_fails_with_the_usage_error_status() {
    let out = run("bad", &["--no-such-flag"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("--no-such-flag"),
        "{}",
        text(&out.stderr)
    );
}

/// The modes that do their work and exit (T1143, `vix::headless`) do it here
/// as in the terminal `vix`, and never open a window.
#[test]
fn export_settings_writes_its_file_and_exits() {
    let scratch = Scratch::new("export");
    let bundle = scratch.0.join("bundle.json");
    let path = bundle.to_string_lossy().into_owned();
    let out = run_in(&scratch, &["--export-settings", &path]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(bundle.is_file(), "the bundle was written");
    assert!(text(&out.stdout).contains(&path), "{}", text(&out.stdout));

    // A failure is this process's exit status, too.
    let missing = scratch.0.join("missing.json");
    let out = run_in(&scratch, &["--import-settings", &missing.to_string_lossy()]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
}

#[test]
fn doctor_plugin_and_mcp_run_and_exit() {
    let scratch = Scratch::new("modes");
    // `--mcp` serves until its input ends; here it is empty.
    for args in [&["--doctor"][..], &["--plugin", "list"], &["--mcp"]] {
        let out = run_in(&scratch, args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
}
