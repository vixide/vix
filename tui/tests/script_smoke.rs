//! Scripted sessions of the real `vix` binary (T1037; `spec/test`,
//! "Scripted sessions"): `scripts/smoke.script` played headless with
//! `--script`, `--size` and an isolated `--config-dir`, plus the exit
//! status and `FILE:LINE: message` report of a script that fails. No
//! terminal is involved, so these run everywhere `cargo test` does; the
//! smoke scripts run on Unix, and `scripts/smoke-terminal.script`, which
//! types POSIX shell syntax into the integrated terminal, only in a build
//! with the `terminal` feature (the others have no Tools → Terminal).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const VIX: &str = env!("CARGO_BIN_EXE_vix");

/// A fresh, empty workspace folder for one test.
fn workspace(tag: &str) -> PathBuf {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-script-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dunce::canonicalize(&dir).unwrap()
}

/// Run `vix args…` in `dir` with a throwaway home and `/bin/sh` as the
/// shell, with no script named by the environment.
fn vix(dir: &Path, args: &[&str]) -> Output {
    Command::new(VIX)
        .args(args)
        .current_dir(dir)
        .env("HOME", dir.join(".home"))
        .env("SHELL", "/bin/sh")
        .env_remove("VIX_SCRIPT")
        .env_remove("VIX_CONFIG_DIR")
        .env_remove("VIX_TEST_FRAME_FILE")
        .output()
        .unwrap()
}

/// Play `text` as `t.script` in a fresh workspace: the output.
fn play(tag: &str, text: &str) -> (PathBuf, Output) {
    let dir = workspace(tag);
    std::fs::write(dir.join("t.script"), text).unwrap();
    let out = vix(
        &dir,
        &[
            "--locale",
            "en",
            "--config-dir",
            ".vix-home",
            "--size",
            "100x30",
            "--script",
            "t.script",
        ],
    );
    (dir, out)
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Copy `scripts/NAME` into a fresh workspace and play it there at 120x40
/// with an isolated user folder and English text: the folder and output.
#[cfg(unix)]
fn play_repo_script(name: &str) -> (PathBuf, Output) {
    let dir = workspace(name.trim_end_matches(".script"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    std::fs::copy(root.join("scripts").join(name), dir.join(name)).unwrap();
    let args = [
        "--locale",
        "en",
        "--config-dir",
        ".vix-home",
        "--size",
        "120x40",
    ];
    let out = vix(&dir, &[&args[..], &["--script", name]].concat());
    (dir, out)
}

#[cfg(unix)]
#[test]
fn the_smoke_script_passes_headless() {
    let (dir, out) = play_repo_script("smoke.script");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        std::fs::read(dir.join("notes.txt")).unwrap(),
        b"second line\nhello from the smoke script\n"
    );
    let split: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("smoke-out/split.json")).unwrap())
            .unwrap();
    assert_eq!(split["version"], 1);
    assert_eq!(split["panes"], 2, "the palette's Split Vertically ran");
    assert_eq!(split["size"]["width"], 120);
    let last: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("smoke-out/final.json")).unwrap())
            .unwrap();
    assert_eq!(last["tabs"][0]["path"], "notes.txt");
    assert_eq!(last["tabs"][0]["dirty"], false);
    // Everything Vix keeps went into the isolated folder, the session included.
    assert!(dir.join(".vix-home/config/vix/session.toml").is_file());
    assert!(
        !dir.join(".home").exists(),
        "nothing was written to the home"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(all(unix, feature = "terminal"))]
#[test]
fn the_terminal_smoke_script_passes_headless() {
    let (dir, out) = play_repo_script("smoke-terminal.script");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let terminal = std::fs::read_to_string(dir.join("smoke-out/terminal.txt")).unwrap();
    assert!(
        terminal.lines().any(|l| l.contains("vix-smoke-42")),
        "{terminal}"
    );
    let state: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("smoke-out/terminal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(state["terminals"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wait_that_times_out_fails_with_its_line_and_the_screen() {
    let (dir, out) = play(
        "timeout",
        "key esc\n# comment\nwait-for never-on-screen timeout=200\nquit\n",
    );
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(
        err.starts_with("t.script:3: ") && err.contains("never-on-screen") && err.contains("200"),
        "{err}"
    );
    assert!(
        err.lines()
            .any(|l| l.starts_with("| ") && l.contains("File")),
        "the last screen: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_file_assertion_fails_with_its_line() {
    let (dir, out) = play(
        "assert",
        "key esc\ntype abc\naction file.save\nwait-for \"Save as\"\ntype a.txt\nkey enter\n\
         assert-file a.txt \"abd\"\nquit\n",
    );
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(
        err.starts_with("t.script:7: ") && err.contains("a.txt"),
        "{err}"
    );
    assert!(
        std::fs::read(dir.join("a.txt"))
            .unwrap()
            .starts_with(b"abc"),
        "the save itself happened"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_action_fails_and_a_bad_script_exits_2() {
    let (dir, out) = play("action", "action no.such.action\n");
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).starts_with("t.script:1: "), "{}", stderr(&out));
    let _ = std::fs::remove_dir_all(&dir);

    let (dir, out) = play("parse", "key esc\n\nfrobnicate\n");
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("t.script:3: "), "{}", stderr(&out));
    assert!(
        !dir.join(".vix-home").exists(),
        "a bad script starts nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let dir = workspace("missing");
    let out = vix(&dir, &["--config-dir", "h", "--script", "nope.script"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).starts_with("nope.script: "),
        "{}",
        stderr(&out)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_environment_names_a_script_and_size_needs_one() {
    let dir = workspace("env");
    std::fs::write(dir.join("e.script"), "key esc\nstate out.json\nquit\n").unwrap();
    let out = Command::new(VIX)
        .current_dir(&dir)
        .env("HOME", dir.join(".home"))
        .env("VIX_SCRIPT", "e.script")
        .env("VIX_CONFIG_DIR", dir.join("cfg"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("out.json")).unwrap()).unwrap();
    assert_eq!(state["size"]["width"], 120, "the default size");
    assert_eq!(state["quit"], false);
    assert!(dir.join("cfg/config/vix").is_dir());

    let out = vix(&dir, &["--size", "80x24"]);
    assert_ne!(out.status.code(), Some(0), "--size without a script");
    let out = vix(&dir, &["--size", "80", "--script", "e.script"]);
    assert_ne!(out.status.code(), Some(0), "a size that does not parse");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bundle_exit_status_distinguishes_io_failures_from_success() {
    let dir = workspace("bundle-cli");
    let run = |flag, path| vix(&dir, &["--locale", "fr", "--config-dir", "cfg", flag, path]);
    for (flag, path) in [("--import-settings", "missing"), ("--export-settings", ".")] {
        let output = run(flag, path);
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(
            stderr(&output).contains("paramètres"),
            "{}",
            stderr(&output)
        );
    }
    std::fs::create_dir_all(dir.join("cfg/config/vix")).unwrap();
    std::fs::write(dir.join("cfg/config/vix/macros.toml"), "# saved").unwrap();
    assert!(run("--export-settings", "bundle.json").status.success());
    assert!(run("--import-settings", "bundle.json").status.success());
    assert!(dir.join("cfg/config/vix/macros.toml.bak").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn doctor_checks_the_requested_locale_without_saving_it() {
    let dir = workspace("doctor-locale");
    let cfg = dir.join("cfg/config/vix");
    std::fs::create_dir_all(&cfg).unwrap();
    let file = cfg.join("config.toml");
    std::fs::write(&file, "locale = \"en\"\n").unwrap();
    let out = vix(&dir, &["--config-dir", "cfg", "--locale", "fr", "--doctor"]);
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(report.contains("« fr »"), "{report}");
    assert_eq!(std::fs::read_to_string(file).unwrap(), "locale = \"en\"\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn diff_help_matches_the_editable_left_pane() {
    let dir = workspace("diff-help");
    let help = String::from_utf8(vix(&dir, &["--help"]).stdout).unwrap();
    assert!(help.contains("both sides editable"), "{help}");
    std::fs::write(dir.join("left.txt"), "old\n").unwrap();
    std::fs::write(dir.join("right.txt"), "new\n").unwrap();
    std::fs::write(
        dir.join("diff.script"),
        "key esc\ntype X\naction file.save\n",
    )
    .unwrap();
    let out = vix(
        &dir,
        &[
            "--config-dir",
            "cfg",
            "--script",
            "diff.script",
            "--diff",
            "left.txt",
            "right.txt",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("left.txt")).unwrap(),
        "Xold\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("right.txt")).unwrap(),
        "new\n"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
