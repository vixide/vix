//! T997: outside programs with nothing on `PATH`. The test re-executes its
//! own binary with `PATH` set to one empty folder and a throwaway `HOME`,
//! then runs one action per program family and checks the user sees the
//! family's "not installed" message, not a hang, a panic or a misleading
//! one (with no git, Git actions said "not a Git repository").
#![cfg(all(
    unix,
    feature = "git",
    feature = "jj",
    feature = "tasks",
    feature = "terminal"
))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::path::Path;
use std::process::Command;

use vix::app::App;
use vix::settings::Settings;
use vix_i18n::t;

/// Marks the sandboxed child.
const SANDBOX_VAR: &str = "VIX_EMPTY_PATH_SANDBOX";

/// Every message the app has posted, oldest first.
fn messages(app: &App) -> Vec<String> {
    app.messages.items.iter().map(|m| m.text.clone()).collect()
}

/// A trusted workspace with a TypeScript file formatted by Prettier, and a
/// `.jj` folder so the Jujutsu actions get as far as running `jj`.
fn workspace(home: &Path) -> App {
    let root = home.join("work");
    std::fs::create_dir_all(root.join(".jj")).unwrap();
    // The trust is stored by the canonical path (macOS's /var is /private/var).
    let root = dunce::canonicalize(&root).unwrap();
    std::fs::write(root.join("a.ts"), "let a=1\n").unwrap();
    let session = home.join("session.toml");
    let mut s = vix_session::Session::default();
    s.set_scripts_trusted(&root.to_string_lossy(), Some(true));
    s.save_to(&session).unwrap();
    let mut settings = Settings::default();
    settings.save.prettier_languages = vec!["typescript".into()];
    let mut app = App::new(root.clone(), settings).with_session_path(session);
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
    app.open_initial(&root.join("a.ts"));
    app
}

fn body() {
    assert_eq!(
        std::env::var_os("PATH").unwrap(),
        std::env::var_os("VIX_EMPTY_BIN").unwrap()
    );
    let home = std::env::var_os("HOME").expect("sandbox HOME");
    let mut app = workspace(Path::new(&home));

    // git: the Git menu's actions say git is missing, with how to get it.
    app.run_action("git.status");
    let git = t_git_missing();
    assert_eq!(app.status, git, "git.status");
    assert!(messages(&app).contains(&git), "{:?}", messages(&app));

    // Prettier: Format Document names the missing formatter, and the
    // buffer is left as it was.
    app.run_action("lsp.format");
    assert_eq!(app.status, t!("status.prettier_missing").to_string());
    let text = app
        .editor
        .active_tab()
        .map_or_default(vix::editor::Tab::text);
    assert_eq!(text, "let a=1\n");

    // Remote workspaces: the program that reaches the target is named.
    for (name, host, program) in [
        ("ssh://vix-t997.invalid/srv", "vix-t997.invalid", "ssh"),
        ("docker://vix-t997-ctr/srv", "docker:vix-t997-ctr", "docker"),
    ] {
        let mut files = vec![std::path::PathBuf::from(name)];
        let err = vix::remote::connect_cli(&mut files, "off").unwrap_err();
        let want = t!("msg.remote_program_missing", host = host, program = program);
        assert_eq!(err, want.to_string(), "{name}");
    }

    // A dock command line: the shell itself is named when it is missing.
    app.run_action("tools.run_command");
    for c in "echo hi".chars() {
        app.on_key(vix_input::KeyEvent::new(
            vix_input::KeyCode::Char(c),
            vix_input::KeyModifiers::NONE,
        ));
    }
    app.on_key(vix_input::KeyEvent::new(
        vix_input::KeyCode::Enter,
        vix_input::KeyModifiers::NONE,
    ));
    let sh = t!("msg.program_not_installed", program = "sh").to_string();
    let failed = t!("msg.command_failed", error = sh.as_str()).to_string();
    assert!(messages(&app).contains(&failed), "{:?}", messages(&app));
    assert_eq!(
        app.bottom_dock.lines.last(),
        Some(&format!("[error: {sh}]"))
    );

    // Azure CLI: a request whose token comes from `az` names it.
    let http = Path::new(&home).join("work").join("a.http");
    std::fs::write(
        &http,
        "GET https://vix-t997.invalid/\nAuthorization: Bearer {{$aadToken}}\n",
    )
    .unwrap();
    app.open_initial(&http);
    app.run_action("tools.http_send");
    // The token is a secret, so Vix asks before reading it; yes reads it.
    app.on_key(vix_input::KeyEvent::new(
        vix_input::KeyCode::Char('y'),
        vix_input::KeyModifiers::NONE,
    ));
    let az = t!("msg.http_az_missing").to_string();
    assert!(messages(&app).contains(&az), "{:?}", messages(&app));

    // Poppler: opening a PDF names the missing renderer and opens nothing.
    app.picker = Some(ratatui_image::picker::Picker::halfblocks());
    let pdf = Path::new(&home).join("work").join("b.pdf");
    std::fs::write(&pdf, "%PDF-1.4\n%%EOF\n").unwrap();
    let tabs = app.editor.tabs.len();
    app.open_initial(&pdf);
    let poppler = t!("msg.pdf_no_renderer").to_string();
    assert_eq!(app.status, poppler);
    assert!(messages(&app).contains(&poppler), "{:?}", messages(&app));
    assert_eq!(app.editor.tabs.len(), tabs, "no PDF tab opens");

    // The terminal: a SHELL given by name is looked up on PATH, and a missing
    // one is named, with what to do, before any terminal opens.
    assert_eq!(std::env::var("SHELL").as_deref(), Ok("zsh"));
    app.run_action("terminal.new");
    let shell = t!("msg.terminal_shell_missing", shell = "zsh").to_string();
    assert!(messages(&app).contains(&shell), "{:?}", messages(&app));
    assert!(!app.terminal_visible(), "no terminal opened");

    // jj: a Jujutsu action names jj and how to get it.
    app.run_action("jj.status");
    assert!(
        app.bottom_dock
            .lines
            .iter()
            .any(|l| l == "$ jj --no-pager status"),
        "{:?}",
        app.bottom_dock.lines
    );
    let jj = t!("msg.jj_not_installed").to_string();
    assert!(messages(&app).contains(&jj), "{:?}", messages(&app));
}

fn t_git_missing() -> String {
    t!("msg.git_not_installed").to_string()
}

#[test]
fn outside_programs_with_an_empty_path() {
    if std::env::var_os(SANDBOX_VAR).is_some() {
        body();
        return;
    }
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-empty-path-{}", std::process::id()));
    let bin = base.join("bin");
    let home = base.join("home");
    let config = base.join("config");
    for dir in [&bin, &home, &config] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &crate::test_path(module_path!(), "outside_programs_with_an_empty_path"),
            "--nocapture",
        ])
        .current_dir(&home)
        .env(SANDBOX_VAR, "1")
        .env("PATH", &bin)
        .env("VIX_EMPTY_BIN", &bin)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("SHELL", "zsh")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&base);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    eprintln!("{stdout}\n{stderr}");
    assert!(
        output.status.success(),
        "the sandboxed test failed:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("1 passed"),
        "the sandboxed test did not run:\n{stdout}"
    );
}
