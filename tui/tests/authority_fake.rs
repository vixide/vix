//! T710/T711: the App's explorer, open and save work against a
//! [`FakeAuthority`] whose paths don't exist on this machine.
//!
//! The authority slot is process-wide, so this is a module of the
//! `authority` test binary (`tests/authority.rs`) and each `#[test]` holds
//! that binary's slot lock: installing the fake here can't leak into any other
//! test.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::settings::Settings;
use vix_authority::{Authority, FakeAuthority};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn screen(app: &mut App) -> String {
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let buf = term.backend().buffer();
    (0..30)
        .map(|y| (0..100).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn explorer_open_and_save_go_through_an_installed_fake_authority() {
    let _slot = crate::slot();
    let scratch = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-authority-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let fake = Arc::new(FakeAuthority::new(scratch.join("remote")).unwrap());
    let backing = fake.backing().to_path_buf();
    std::fs::create_dir_all(backing.join("proj/src")).unwrap();
    std::fs::write(backing.join("proj/src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(backing.join("proj/zz-remote-only.txt"), "x\n").unwrap();
    let previous = vix_authority::install(Arc::<FakeAuthority>::clone(&fake));

    // `/proj` exists only inside the fake: everything below must reach it
    // through the authority.
    let root = PathBuf::from("/proj");
    assert!(!root.join("zz-remote-only.txt").exists());
    let mut app =
        App::new(root.clone(), Settings::default()).with_session_path(scratch.join("session.toml"));

    // Explorer: the tree lists the fake's directory.
    let shown = screen(&mut app);
    assert!(shown.contains("zz-remote-only.txt"), "{shown}");
    assert!(
        fake.calls()
            .iter()
            .any(|c| c.op == "read_dir" && c.path == root)
    );

    // Open: the buffer holds the fake file's text.
    let main = root.join("src/main.rs");
    app.open_initial(&main);
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.path.as_deref(), Some(main.as_path()));
    assert_eq!(tab.text(), "fn main() {}\n");

    // Save: the edit lands in the backing file, atomically.
    fake.clear_calls();
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    assert!(app.editor.insert_str("// remote\n", area));
    app.run_action("file.save");
    assert_eq!(
        std::fs::read_to_string(backing.join("proj/src/main.rs")).unwrap(),
        "// remote\nfn main() {}\n"
    );
    assert!(
        fake.calls()
            .iter()
            .any(|c| c.op == "write_atomic" && c.path == main)
    );
    assert!(fake.exists(Path::new("/proj/src/main.rs")));

    // IM anchored threads (T712 step 1): a comment's thread file is a
    // workspace file, so it is written into the fake, not the local disk.
    fake.clear_calls();
    app.editor.goto(1, Some(1), area);
    app.run_action("im.comment_line");
    assert!(app.prompt.is_some(), "a prompt asks for the comment");
    for c in "remote thread".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let threads = backing.join("proj/.vix/im/threads");
    let written: Vec<_> =
        std::fs::read_dir(&threads).map_or_default(|d| d.flatten().map(|e| e.path()).collect());
    assert_eq!(written.len(), 1, "one thread file in the fake: {written:?}");
    assert!(!Path::new("/proj/.vix").exists());
    assert!(
        fake.calls()
            .iter()
            .any(|c| c.op == "write_atomic" && c.path.starts_with(root.join(".vix/im/threads")))
    );

    // Project → Subproject (T800c): the nearest manifest is found by asking
    // the authority about the active file's ancestors, not by walking the
    // workspace; the answer is a remote directory.
    #[cfg(feature = "tasks")]
    {
        std::fs::create_dir_all(backing.join("proj/svc/api/src")).unwrap();
        std::fs::write(backing.join("proj/Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(backing.join("proj/svc/api/Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(backing.join("proj/svc/api/src/lib.rs"), "\n").unwrap();
        app.open_initial(&root.join("svc/api/src/lib.rs"));
        fake.clear_calls();
        app.run_action("project.subproject.find_file");
        assert_eq!(
            app.palette_file_scope(),
            Some("svc/api"),
            "status: {}",
            app.status
        );
        let calls = fake.calls();
        assert!(
            calls
                .iter()
                .any(|c| c.op == "metadata" && c.path == root.join("svc/api/Cargo.toml")),
            "{calls:?}"
        );
        assert!(
            calls.iter().all(|c| c.op != "metadata"
                || root
                    .join("svc/api/src")
                    .starts_with(c.path.parent().unwrap())),
            "only the active file's ancestors are asked about: {calls:?}"
        );
        app.palette = None;
    }

    vix_authority::install(previous);
    let _ = std::fs::remove_dir_all(&scratch);
}

/// A workspace that exists twice at one path (T1081): on this machine, and in
/// the installed fake. Only the fake's copy is the workspace; whatever the App
/// does must leave the local one alone.
#[cfg(feature = "git")]
struct Twice {
    _slot: std::sync::MutexGuard<'static, ()>,
    scratch: PathBuf,
    /// The workspace's path: this machine's directory, and the fake's name.
    root: PathBuf,
    /// Where the fake keeps the workspace.
    backing: PathBuf,
    previous: Option<Arc<dyn Authority>>,
}

#[cfg(feature = "git")]
impl Twice {
    /// `name` holds `local` on this machine and `remote`, committed, in the fake.
    fn new(tag: &str, name: &str, local: &[u8], remote: &[u8]) -> Self {
        let slot = crate::slot();
        let scratch = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-authority-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let root = scratch.join("work");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(name), local).unwrap();
        let fake = Arc::new(FakeAuthority::new(scratch.join("remote")).unwrap());
        let backing = fake.to_backing(&root).unwrap();
        std::fs::create_dir_all(&backing).unwrap();
        std::fs::write(backing.join(name), remote).unwrap();
        let twice = Twice {
            _slot: slot,
            scratch,
            root,
            backing,
            previous: Some(vix_authority::install(fake)),
        };
        twice.git(&["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "/dev/null"),
        ] {
            twice.git(&["config", key, value]);
        }
        twice.git(&["add", "-A"]);
        twice.git(&["commit", "-q", "-m", "base"]);
        twice
    }

    /// Run git in the fake's copy and return what it printed.
    fn git(&self, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&self.backing)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn app(&self, settings: Settings) -> App {
        App::new(self.root.clone(), settings).with_session_path(self.scratch.join("session.toml"))
    }
}

#[cfg(feature = "git")]
impl Drop for Twice {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            vix_authority::install(previous);
        }
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

/// Cleanup before commit reads, rewrites and stages the workspace's file, not
/// one of the same path on this machine (T1081).
#[cfg(feature = "git")]
#[test]
fn cleanup_before_commit_leaves_a_local_file_of_the_same_path_alone() {
    let local = b"mine  \n\n\n";
    let work = Twice::new("cleanup", "a.txt", local, b"base\n");
    std::fs::write(work.backing.join("a.txt"), "theirs  \n\n\n").unwrap();
    work.git(&["add", "a.txt"]);

    let mut settings = Settings::default();
    settings.commit.cleanup_on_commit = true;
    let mut app = work.app(settings);
    app.refresh_git();
    app.run_action("git.changes");
    app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert!(app.prompt.is_some(), "status: {}", app.status);
    for c in "tidy".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    assert_eq!(
        std::fs::read(work.root.join("a.txt")).unwrap(),
        local,
        "the local file is not the workspace's"
    );
    assert_eq!(work.git(&["log", "-1", "--format=%s"]), "tidy\n");
    assert_eq!(work.git(&["show", "HEAD:a.txt"]), "theirs\n");
    assert_eq!(
        std::fs::read_to_string(work.backing.join("a.txt")).unwrap(),
        "theirs\n"
    );
}

/// Pasting a file into its own folder looks for a free "copy" name in the
/// workspace, so it never overwrites a file only the workspace has (T1081).
#[cfg(feature = "git")]
#[test]
fn a_pasted_copy_does_not_overwrite_a_file_only_the_workspace_has() {
    let work = Twice::new("paste", "a.txt", b"mine\n", b"theirs\n");
    let mut app = work.app(Settings::default());
    // Made after the explorer read the folder, so the last row is a.txt.
    std::fs::write(work.backing.join("a copy.txt"), "keep me\n").unwrap();
    app.focus = vix::app::Focus::Explorer;
    for _ in 0..3 {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    for c in ['c', 'v'] {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    }
    let read = |name: &str| std::fs::read_to_string(work.backing.join(name)).unwrap();
    assert_eq!(read("a copy.txt"), "keep me\n");
    assert_eq!(read("a copy 2.txt"), "theirs\n");
}

/// The change gutter against the file on disk compares with the workspace's
/// file, in its own encoding (T1081).
#[cfg(feature = "git")]
#[test]
fn the_disk_gutter_compares_with_the_workspaces_file() {
    // "café" in Latin-1: not UTF-8.
    let work = Twice::new("gutter", "a.txt", b"mine\nother\n", b"caf\xe9\ntwo\n");
    let mut settings = Settings::default();
    settings.git_gutter_base = "disk".into();
    let mut app = work.app(settings);
    app.refresh_git();
    app.open_initial(&work.root.join("a.txt"));
    app.refresh_git_gutter();
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "café\ntwo\n");
    assert!(
        tab.editor.gutter_marks().is_none_or(Vec::is_empty),
        "an unedited file has no marks against the disk: {:?}",
        tab.editor.gutter_marks()
    );
}

/// An environment is looked for on this machine, so a remote workspace shows
/// none, whatever the local folder of the same path holds (T1094).
#[cfg(feature = "git")]
#[test]
fn a_remote_workspace_has_no_local_environment() {
    let work = Twice::new("env", "a.txt", b"mine\n", b"theirs\n");
    let bin = work.root.join(".venv/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("python"), "").unwrap();
    std::fs::write(work.root.join(".venv/pyvenv.cfg"), "").unwrap();
    let mut app = work.app(Settings::default());
    app.run_action("project.reload_env");
    assert_eq!(app.status, "No project environment found");
}

/// An agent runs on this machine and can't reach remote files (T1094).
#[cfg(all(feature = "git", feature = "ai"))]
#[test]
fn an_agent_does_not_start_in_a_remote_workspace() {
    let work = Twice::new("agent", "a.txt", b"mine\n", b"theirs\n");
    let mut settings = Settings::default();
    settings.ai_agents = vec!["/nonexistent/agent".to_string()];
    let mut app = work.app(settings);
    for action in ["ai.agent_start", "ai.agent_resume"] {
        app.status.clear();
        app.run_action(action);
        assert_eq!(
            app.status, "Agents run on this machine. Open a local workspace to start one.",
            "{action}"
        );
    }
    assert!(!app.acp_running());
}
