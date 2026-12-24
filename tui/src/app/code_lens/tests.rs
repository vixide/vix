//! Tests of the lens bookkeeping, the command parsers and running a lens.

use super::*;
use serde_json::json;

#[test]
fn debounce_waits_for_quiet_and_restarts_on_each_edit() {
    let t0 = Instant::now();
    let mut st = LensState::default();
    st.observe(1, t0);
    assert!(st.refresh.take(t0), "first sighting refreshes at once");
    assert!(!st.refresh.take(t0), "only once");
    st.observe(1, t0);
    assert!(!st.refresh.take(t0 + LENS_DEBOUNCE), "no edit, no refresh");
    // An edit, then another 300ms later: due 500ms after the last one.
    st.observe(2, t0);
    st.observe(3, t0 + Duration::from_millis(300));
    assert!(!st.refresh.take(t0 + LENS_DEBOUNCE));
    assert!(st.refresh.take(t0 + Duration::from_millis(800)));
}

#[test]
fn a_save_or_server_refresh_is_due_immediately() {
    let t0 = Instant::now();
    let mut d = Debounce::default();
    d.after(t0, LENS_DEBOUNCE);
    d.now(t0);
    assert!(d.take(t0), "now() overrides a pending debounce");
}

#[test]
fn local_lenses_yield_to_server_lenses_on_the_same_line() {
    let lsp = |line, title: &str| Lens {
        line,
        title: title.into(),
        action: LensAction::Lsp {
            command: "c".into(),
            arguments: json!([]),
        },
    };
    let local = |line| Lens {
        line,
        title: "Run test".into(),
        action: LensAction::Test {
            command: "cargo test".into(),
        },
    };
    let st = LensState {
        lsp: vec![lsp(4, "Run"), lsp(1, "2 references")],
        local: vec![local(4), local(9)],
        ..LensState::default()
    };
    let shown: Vec<(usize, String)> = st.shown().into_iter().map(|l| (l.line, l.title)).collect();
    assert_eq!(
        shown,
        vec![
            (1, "2 references".to_string()),
            (4, "Run".to_string()),
            (9, "Run test".to_string())
        ]
    );
}

#[test]
fn a_duplicate_resolve_reply_does_not_duplicate_the_lens() {
    let range = json!({"start": {"line": 1, "character": 0}});
    let lens = || Lens {
        line: 1,
        title: "2 references".into(),
        action: LensAction::Lsp {
            command: "c".into(),
            arguments: json!([]),
        },
    };
    let mut st = LensState {
        unresolved: vec![(1, json!({"range": range}), true)],
        ..LensState::default()
    };
    assert!(st.resolved(&range, lens()));
    // The second reply for the same lens (a refresh re-asked it).
    assert!(!st.resolved(&range, lens()));
    assert_eq!(st.shown().len(), 1);
}

#[test]
fn titles_lose_icon_markup() {
    assert_eq!(clean_title("$(play) Run Test"), "Run Test");
    assert_eq!(clean_title("▶\u{fe0e} Run "), "▶\u{fe0e} Run");
    assert_eq!(clean_title("odd $(unclosed"), "odd $(unclosed");
}

#[test]
fn rust_analyzer_runnables_become_cargo_commands() {
    let r = json!({
        "label": "test tests::it_works",
        "kind": "cargo",
        "args": {
            "workspaceRoot": "/w",
            "cargoArgs": ["test", "--package", "demo", "--lib"],
            "executableArgs": ["tests::it_works", "--exact", "--nocapture"]
        }
    });
    let (cmd, dir) = runnable_command(&r).unwrap();
    assert_eq!(
        cmd,
        "cargo test --package demo --lib -- tests::it_works --exact --nocapture"
    );
    assert_eq!(dir, Some(PathBuf::from("/w")));
    let shell = json!({"kind": "shell", "args": {"program": "npm", "args": ["run", "a b"]}});
    assert_eq!(runnable_command(&shell).unwrap().0, "npm run 'a b'");
    assert_eq!(runnable_command(&json!({})), None);
}

#[test]
fn a_debug_lens_without_an_rs_adapter_builds_nothing() {
    let s = crate::test_scratch::Scratch::new("t821-lens");
    let mut app = crate::app::cov4::app_at(s.path());
    let args = serde_json::json!([{
        "kind": "cargo",
        "args": {"cargoArgs": ["test"], "workspaceRoot": s.path().to_string_lossy()}
    }]);
    app.run_lsp_lens_command("Debug", "rust-analyzer.debugSingle", &args);
    assert_eq!(app.status, t!("status.debug_no_adapter").to_string());
    assert!(app.running_command.is_none());
}

#[test]
fn rust_analyzer_debug_runnables_become_no_run_builds() {
    let r = json!({
        "kind": "cargo",
        "args": {
            "workspaceRoot": "/w",
            "cwd": "/w/demo",
            "cargoArgs": ["test", "--package", "demo", "--lib"],
            "executableArgs": ["tests::it_works", "--exact"]
        }
    });
    let (cmd, exe, dir) = debug_runnable_build(&r).unwrap();
    assert_eq!(
        cmd,
        "cargo test --no-run --package demo --lib --message-format=json"
    );
    assert_eq!(exe, ["tests::it_works", "--exact"]);
    assert_eq!(dir, Some(PathBuf::from("/w/demo")));
    let run = json!({"args": {"cargoArgs": ["run", "--bin", "a b"], "cargoExtraArgs": ["-q"]}});
    assert_eq!(
        debug_runnable_build(&run).unwrap().0,
        "cargo build --bin 'a b' -q --message-format=json"
    );
    let bench = json!({"args": {"cargoArgs": ["bench"]}});
    assert_eq!(
        debug_runnable_build(&bench).unwrap().0,
        "cargo bench --no-run --message-format=json"
    );
    assert_eq!(
        debug_runnable_build(&json!({"args": {"cargoArgs": ["check"]}})),
        None
    );
    assert_eq!(
        debug_runnable_build(&json!({"args": {"cargoArgs": []}})),
        None
    );
    assert_eq!(
        debug_runnable_build(&json!({"kind": "shell", "args": {}})),
        None
    );
}

#[test]
fn show_references_arguments_parse() {
    let args = json!(["file:///a.rs", {"line": 0, "character": 0}, [
        {"uri": "file:///b.rs", "range": {"start": {"line": 4, "character": 2},
                                          "end": {"line": 4, "character": 5}}}
    ]]);
    assert_eq!(
        reference_locations(&args),
        vec![(PathBuf::from("/b.rs"), 4, 2)]
    );
}

#[test]
fn run_lsp_lens_command_handles_rust_analyzer_run_single() {
    let dir = vix_fileops::user_dirs::temp_dir().join(format!("vix-cl-run-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let mut app = crate::app::App::new(dir.clone(), crate::settings::Settings::default());
    let args = json!([{
        "label": "test_one",
        "kind": "shell",
        "args": {
            "program": "true",
            "args": []
        }
    }]);
    app.run_lsp_lens_command("Run One", "rust-analyzer.runSingle", &args);
    assert_eq!(
        app.status,
        t!("status.lens_run", title = "Run One").to_string()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Under a symlinked workspace root the tab holds the file's canonical
/// path; the "Run test" lens still names it relative to the root.
#[cfg(unix)]
#[test]
fn local_test_lenses_name_the_file_relative_to_a_symlinked_root() {
    let real = crate::test_scratch::Scratch::new("lens-real");
    let holder = crate::test_scratch::Scratch::new("lens-link");
    let link = holder.path().join("ws");
    std::os::unix::fs::symlink(real.path(), &link).unwrap();
    std::fs::create_dir_all(real.path().join("tests")).unwrap();
    std::fs::write(
        real.path().join("tests/test_a.py"),
        "def test_one():\n    assert True\n",
    )
    .unwrap();
    let mut app = crate::app::cov4::app_at(&link);
    app.open_path(&link.join("tests/test_a.py"), false);
    let lenses = app.local_test_lenses();
    let Some(Lens {
        action: LensAction::Test { command },
        ..
    }) = lenses.first()
    else {
        panic!("a Run test lens: {lenses:?}");
    };
    let real_text = real.path().to_string_lossy().into_owned();
    assert!(command.contains("tests/test_a.py"), "{command}");
    assert!(!command.contains(&real_text), "{command}");
}

#[test]
fn k4_code_lens_edge_branches() {
    let dir = crate::app::cov4::temp("k4-codelens");
    let mut app = crate::app::cov4::app_at(&dir);

    // toggle_code_lens turning ON when code_lenses already has an entry -> L284
    app.code_lenses
        .insert(dir.join("a.rs"), LensState::default());
    app.settings.language_features.code_lens = false;
    app.toggle_code_lens();
    assert!(app.settings.language_features.code_lens);

    // resolve_visible_lenses for an unknown path -> L379
    app.resolve_visible_lenses(&dir.join("unknown.rs"));

    // apply_code_lenses for a path not open in tabs -> L422
    app.apply_code_lenses(&dir.join("unknown.rs"));

    // local_test_lenses on untitled tab (path==None) and with no active tab -> L428, L431
    app.editor.new_tab_with_content("fn main() {}\n");
    assert_eq!(app.local_test_lenses().len(), 0);
    app.editor.tabs.clear();
    assert_eq!(app.local_test_lenses().len(), 0);

    // run_lsp_lens_command with workspaceRoot dir field -> L557
    let args = json!([{
        "label": "test_dir",
        "kind": "shell",
        "args": {
            "program": "true",
            "args": [],
            "workspaceRoot": dir.to_string_lossy()
        }
    }]);
    app.run_lsp_lens_command("Run Dir", "rust-analyzer.runSingle", &args);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refresh_keeps_the_old_lens_until_its_new_one_is_resolved() {
    let lens = |line, title: &str| Lens {
        line,
        title: title.to_string(),
        action: LensAction::Lsp {
            command: "c".to_string(),
            arguments: json!([]),
        },
    };
    let titles = |st: &LensState| -> Vec<(usize, String)> {
        st.shown().into_iter().map(|l| (l.line, l.title)).collect()
    };
    let range = json!({"start": {"line": 1}});
    let mut st = LensState {
        lsp: vec![lens(1, "2 references"), lens(4, "gone")],
        local: vec![lens(1, "Run test")],
        ..LensState::default()
    };
    // The refresh lists line 1 again, unresolved, and line 4 no more.
    st.before = st.server_lenses();
    st.lsp = Vec::new();
    st.unresolved = vec![(1, json!({"range": range}), false)];
    assert_eq!(titles(&st), [(1, "2 references".to_string())]);
    // A second refresh before the answer changes nothing.
    st.before = st.server_lenses();
    assert_eq!(titles(&st), [(1, "2 references".to_string())]);
    assert!(st.resolved(&range, lens(1, "3 references")));
    assert_eq!(titles(&st), [(1, "3 references".to_string())]);
}
