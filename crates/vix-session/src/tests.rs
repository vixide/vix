//! The session store's tests.

use super::*;

/// A fresh `session.toml` path in its own temporary directory.
fn temp_session(tag: &str) -> std::path::PathBuf {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-session-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("session.toml")
}

#[test]
fn the_last_seen_version_is_recorded_and_survives_a_session_save() {
    let path = temp_session("seen-version");
    assert_eq!(Session::last_seen_version_from(&path), None);
    let mut s = Session::default();
    s.set_workspace(ws("/tmp/a"));
    s.save_to(&path).unwrap();
    Session::record_seen_version_to(&path, "3.0.0").unwrap();
    assert_eq!(
        Session::last_seen_version_from(&path).as_deref(),
        Some("3.0.0")
    );
    // Recording the version kept the workspaces ...
    assert!(Session::load_from(&path).workspace("/tmp/a").is_some());
    // ... and a later session save keeps the version.
    let mut s = Session::load_from(&path);
    s.set_workspace(ws("/tmp/b"));
    s.save_to(&path).unwrap();
    assert_eq!(
        Session::last_seen_version_from(&path).as_deref(),
        Some("3.0.0")
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("last_seen_version = \"3.0.0\""), "{text}");
    assert_eq!(Session::load_from(&path).workspaces.len(), 2);
    Session::record_seen_version_to(&path, "3.1.0").unwrap();
    assert_eq!(
        Session::last_seen_version_from(&path).as_deref(),
        Some("3.1.0")
    );
}

#[test]
fn bookmarks_round_trip_per_workspace_and_survive_other_writes() {
    let path = temp_session("bookmarks");
    assert_eq!(Session::bookmarks_from(&path, "/a"), []);
    let mut s = Session::default();
    s.set_workspace(ws("/a"));
    s.set_workspace(ws("/b"));
    s.save_to(&path).unwrap();
    let a = vec![
        BookmarkRecord::new("/a/x.rs", 3, 1, Some('A')),
        BookmarkRecord::new("/a/y.rs", 9, 4, None),
    ];
    let b = vec![BookmarkRecord::new("/b/z.rs", 1, 1, Some('7'))];
    Session::record_bookmarks_to(&path, "/a", &a).unwrap();
    Session::record_bookmarks_to(&path, "/b", &b).unwrap();
    assert_eq!(Session::bookmarks_from(&path, "/a"), a);
    assert_eq!(Session::bookmarks_from(&path, "/b"), b);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("mnemonic = \"A\""), "{text}");
    // A session save and a release-notes write keep them ...
    let mut s = Session::load_from(&path);
    s.set_workspace(ws("/a"));
    s.save_to(&path).unwrap();
    Session::record_seen_version_to(&path, "3.2.0").unwrap();
    assert_eq!(Session::bookmarks_from(&path, "/a"), a);
    assert_eq!(Session::bookmarks_from(&path, "/b"), b);
    assert_eq!(Session::load_from(&path).workspaces.len(), 2);
    // ... recording one workspace's replaces only those ...
    Session::record_bookmarks_to(&path, "/a", &[]).unwrap();
    assert_eq!(Session::bookmarks_from(&path, "/a"), []);
    assert_eq!(Session::bookmarks_from(&path, "/b"), b);
    // ... and a workspace the file keeps no session for loses its own.
    Session::record_bookmarks_to(&path, "/gone", &b).unwrap();
    assert_eq!(Session::bookmarks_from(&path, "/gone"), b);
    Session::record_bookmarks_to(&path, "/a", &a).unwrap();
    assert_eq!(Session::bookmarks_from(&path, "/gone"), []);
    assert_eq!(Session::bookmarks_from(&path, "/b"), b);
    // An older file without the key loads with none.
    let old = temp_session("bookmarks-old");
    std::fs::write(&old, "[[workspaces]]\nroot = \"/a\"\n").unwrap();
    assert_eq!(Session::bookmarks_from(&old, "/a"), []);
}

#[test]
fn the_user_file_version_and_bookmarks_round_trip_in_the_isolated_config_dir() {
    // One test, so two writers of the one user file never race.
    Session::record_seen_version("9.9.9").unwrap();
    assert_eq!(Session::last_seen_version().as_deref(), Some("9.9.9"));
    let marks = [BookmarkRecord::new("/r/a.rs", 2, 1, Some('Z'))];
    Session::record_bookmarks("/r", &marks).unwrap();
    assert_eq!(Session::bookmarks("/r"), marks);
    assert_eq!(Session::last_seen_version().as_deref(), Some("9.9.9"));
    let lists = [ChangelistRecord::new("wip", vec!["a.rs".into()], vec![])];
    Session::record_changelists("/r", &lists).unwrap();
    assert_eq!(Session::changelists("/r"), lists);
    assert_eq!(Session::bookmarks("/r"), marks);
}

#[test]
fn changelists_round_trip_per_workspace_and_survive_other_writes() {
    let path = temp_session("changelists");
    assert_eq!(Session::changelists_from(&path, "/a"), []);
    let mut s = Session::default();
    s.set_workspace(ws("/a"));
    s.set_workspace(ws("/b"));
    s.save_to(&path).unwrap();
    let a = vec![
        ChangelistRecord::new("", vec![], vec!["shelved.rs".into()]),
        ChangelistRecord::new("feature", vec!["x.rs".into(), "y.rs".into()], vec![]),
        ChangelistRecord::new("empty", vec![], vec![]),
    ];
    let b = vec![ChangelistRecord::new(
        "docs",
        vec!["README.md".into()],
        vec![],
    )];
    Session::record_changelists_to(&path, "/a", &a).unwrap();
    Session::record_changelists_to(&path, "/b", &b).unwrap();
    assert_eq!(Session::changelists_from(&path, "/a"), a);
    assert_eq!(Session::changelists_from(&path, "/b"), b);
    // An empty default list writes nothing.
    Session::record_changelists_to(&path, "/b", &[ChangelistRecord::default()]).unwrap();
    assert_eq!(Session::changelists_from(&path, "/b"), []);
    Session::record_changelists_to(&path, "/b", &b).unwrap();
    // A session save, a release-notes write and a bookmark write keep them.
    let mut s = Session::load_from(&path);
    s.set_workspace(ws("/a"));
    s.save_to(&path).unwrap();
    Session::record_seen_version_to(&path, "3.2.0").unwrap();
    Session::record_bookmarks_to(&path, "/a", &[BookmarkRecord::new("/a/x.rs", 1, 1, None)])
        .unwrap();
    assert_eq!(Session::changelists_from(&path, "/a"), a);
    assert_eq!(Session::changelists_from(&path, "/b"), b);
    // A workspace the file keeps no session for loses its own.
    Session::record_changelists_to(&path, "/gone", &b).unwrap();
    Session::record_changelists_to(&path, "/a", &a).unwrap();
    assert_eq!(Session::changelists_from(&path, "/gone"), []);
    // An older file without the key loads with none.
    let old = temp_session("changelists-old");
    std::fs::write(&old, "[[workspaces]]\nroot = \"/a\"\n").unwrap();
    assert_eq!(Session::changelists_from(&old, "/a"), []);
}

fn ws(root: &str) -> WorkspaceSession {
    WorkspaceSession {
        root: root.into(),
        ..Default::default()
    }
}

#[test]
fn the_acp_session_survives_a_later_workspace_save_and_a_reload() {
    let mut s = Session::default();
    s.set_acp_session("/a", "agent --acp", "S9");
    s.set_workspace(ws("/a"));
    let saved = s.workspace("/a").unwrap();
    assert_eq!(saved.acp_agent.as_deref(), Some("agent --acp"));
    assert_eq!(saved.acp_session.as_deref(), Some("S9"));
    let text = toml::to_string(&s).unwrap();
    let back: Session = toml::from_str(&text).unwrap();
    assert_eq!(
        back.workspace("/a").unwrap().acp_session.as_deref(),
        Some("S9")
    );
    s.set_acp_session("/a", "agent --acp", "S10");
    assert_eq!(
        s.workspace("/a").unwrap().acp_session.as_deref(),
        Some("S10")
    );
}

#[test]
fn breakpoints_round_trip_and_an_older_file_loads_without_them() {
    let mut w = ws("/a");
    w.breakpoints.push(BreakpointRecord {
        path: "/a/x.py".into(),
        line: 7,
        condition: Some("n > 1".into()),
        ..Default::default()
    });
    w.function_breakpoints.push(FunctionBreakpointRecord {
        name: "main".into(),
        condition: None,
    });
    let mut s = Session::default();
    s.set_workspace(w.clone());
    let back: Session = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
    let saved = back.workspace("/a").unwrap();
    assert_eq!(saved.breakpoints, w.breakpoints);
    assert_eq!(saved.function_breakpoints, w.function_breakpoints);
    let old: Session = toml::from_str("[[workspaces]]\nroot = \"/b\"\n").unwrap();
    assert_eq!(old.workspace("/b").unwrap().breakpoints, []);
}

#[test]
fn set_workspace_keeps_the_trust_decisions() {
    let mut s = Session::default();
    s.set_scripts_trusted("/a", Some(true));
    s.set_remote_trusted("/a", Some(false));
    s.set_jupyter_trusted("/a", Some(true));
    s.set_workspace(ws("/a"));
    let saved = s.workspace("/a").unwrap();
    assert_eq!(saved.scripts_trusted, Some(true));
    assert_eq!(saved.remote_trusted, Some(false));
    assert_eq!(saved.jupyter_trusted, Some(true));
}

#[test]
fn recent_remotes_are_most_recent_first_without_duplicates() {
    let mut s = Session::default();
    for i in 0..12 {
        s.push_recent_remote(&format!("ssh://h{i}/x"));
    }
    s.push_recent_remote("ssh://h5/x");
    assert_eq!(s.recent_remotes.len(), MAX_RECENT_REMOTES);
    assert_eq!(s.recent_remotes[0], "ssh://h5/x");
    assert_eq!(
        s.recent_remotes
            .iter()
            .filter(|r| *r == "ssh://h5/x")
            .count(),
        1
    );
}

#[test]
fn load_existing_from_never_creates_a_file() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-session-ro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let missing = dir.join("session.toml");
    assert!(Session::load_existing_from(&missing).workspaces.is_empty());
    assert!(!missing.exists());
    let mut s = Session::default();
    s.set_workspace(WorkspaceSession {
        root: "/w".into(),
        files: vec!["/w/a.rs".into()],
        ..Default::default()
    });
    std::fs::write(&missing, toml::to_string(&s).unwrap()).unwrap();
    assert_eq!(
        Session::load_existing_from(&missing)
            .workspace("/w")
            .unwrap()
            .files,
        vec!["/w/a.rs".to_string()]
    );
}

#[test]
fn set_workspace_replaces_and_moves_to_front() {
    let mut s = Session::default();
    s.set_workspace(ws("/a"));
    s.set_workspace(ws("/b"));
    // Re-saving /a moves it to the front without duplicating.
    s.set_workspace(WorkspaceSession {
        root: "/a".into(),
        files: vec!["/a/x.rs".into()],
        ..Default::default()
    });
    assert_eq!(s.workspaces.len(), 2);
    assert_eq!(s.workspaces[0].root, "/a");
    assert_eq!(
        s.workspace("/a").unwrap().files,
        vec!["/a/x.rs".to_string()]
    );
}

#[test]
fn jupyter_trust_is_kept_across_workspace_saves() {
    let mut s = Session::default();
    s.set_jupyter_trusted("/j", Some(true));
    assert_eq!(s.workspace("/j").unwrap().jupyter_trusted, Some(true));
    s.set_workspace(WorkspaceSession {
        root: "/j".into(),
        ..Default::default()
    });
    assert_eq!(s.workspace("/j").unwrap().jupyter_trusted, Some(true));
}

#[test]
fn set_scripts_trusted_creates_a_minimal_entry_for_a_new_root() {
    let mut s = Session::default();
    s.set_scripts_trusted("/new", Some(true));
    assert_eq!(s.workspace("/new").unwrap().scripts_trusted, Some(true));
    assert_eq!(
        s.workspace("/new").unwrap().visits,
        0,
        "recording a trust decision is not an \"open\" event"
    );
}

#[test]
fn set_scripts_trusted_updates_an_existing_entry_without_disturbing_it() {
    let mut s = Session::default();
    s.set_workspace(WorkspaceSession {
        root: "/a".into(),
        files: vec!["/a/x.rs".into()],
        ..Default::default()
    });
    s.set_scripts_trusted("/a", Some(false));
    let saved = s.workspace("/a").unwrap();
    assert_eq!(saved.scripts_trusted, Some(false));
    assert_eq!(
        saved.files,
        vec!["/a/x.rs".to_string()],
        "other fields untouched"
    );
    assert_eq!(
        saved.visits, 1,
        "still just the one real open, not bumped again"
    );
}

#[test]
fn frecency_ranks_frequent_and_recent_first() {
    let now = 1_000_000_000i64;
    let mut s = Session::default();
    // /rare: opened once, long ago. /freq: opened several times, recently.
    s.workspaces.push(WorkspaceSession {
        root: "/rare".into(),
        visits: 1,
        last_visit: now - 60 * 86_400, // ~2 months old
        ..Default::default()
    });
    s.workspaces.push(WorkspaceSession {
        root: "/freq".into(),
        visits: 5,
        last_visit: now - 3600, // an hour ago
        ..Default::default()
    });
    let ranked = s.frecency_ordered(now);
    assert_eq!(ranked, vec!["/freq".to_string(), "/rare".to_string()]);
}

#[test]
fn set_workspace_increments_visits() {
    let mut s = Session::default();
    s.set_workspace(ws("/a"));
    s.set_workspace(ws("/a"));
    assert_eq!(
        s.workspace("/a").unwrap().visits,
        2,
        "re-opening counts a visit"
    );
}

#[test]
fn set_workspace_caps_retained_count() {
    let mut s = Session::default();
    for i in 0..(MAX_WORKSPACES + 10) {
        s.set_workspace(ws(&format!("/w{i}")));
    }
    assert_eq!(s.workspaces.len(), MAX_WORKSPACES);
    // The most-recent insert is at the front.
    assert_eq!(s.workspaces[0].root, format!("/w{}", MAX_WORKSPACES + 9));
}

#[test]
fn workspace_missing_is_none() {
    assert!(Session::default().workspace("/nope").is_none());
}

#[test]
fn project_fields_round_trip_through_toml() {
    let mut s = Session::default();
    s.set_workspace(WorkspaceSession {
        root: "/proj".into(),
        project_cmd_compile: Some("cargo build --workspace".into()),
        project_history_compile: vec!["cargo build".into(), "cargo build --workspace".into()],
        project_last_command: Some("cargo build --workspace".into()),
        ..Default::default()
    });
    let toml = toml::to_string(&s).expect("serializes");
    let back: Session = toml::from_str(&toml).expect("deserializes");
    let ws = back.workspace("/proj").expect("round-tripped");
    assert_eq!(
        ws.project_cmd_compile.as_deref(),
        Some("cargo build --workspace")
    );
    assert_eq!(
        ws.project_history_compile,
        vec![
            "cargo build".to_string(),
            "cargo build --workspace".to_string()
        ]
    );
    assert_eq!(
        ws.project_last_command.as_deref(),
        Some("cargo build --workspace")
    );
}

#[test]
fn old_session_toml_without_project_fields_still_loads() {
    // Simulates a `session.toml` written before this feature existed.
    let old_toml = r#"
        [[workspaces]]
        root = "/legacy"
        files = ["/legacy/main.rs"]
        active = 0
    "#;
    let s: Session = toml::from_str(old_toml).expect("old file still parses");
    let ws = s.workspace("/legacy").expect("workspace present");
    assert_eq!(ws.project_cmd_compile, None);
    assert_eq!(ws.project_history_compile, [] as [std::string::String; 0]);
    assert_eq!(ws.project_last_command, None);
}

#[test]
#[cfg(unix)]
fn save_to_narrows_the_file_to_owner_only() {
    // session.toml can carry mildly sensitive content -- open-file paths
    // reveal project structure, a cached project_cmd_* could embed a
    // secret (T133) -- an explicit-path save must come back owner-only
    // regardless of umask.
    use std::os::unix::fs::PermissionsExt as _;
    let path = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-session-mode-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    Session::default().save_to(&path).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    std::fs::remove_file(&path).ok();
}

#[test]
fn a_workspace_whose_age_cannot_be_computed_ranks_last() {
    let mut s = Session::default();
    s.set_workspace(WorkspaceSession {
        root: "/unknown".into(),
        last_visit: i64::MIN,
        ..Default::default()
    });
    s.set_workspace(WorkspaceSession {
        root: "/old".into(),
        last_visit: 1,
        ..Default::default()
    });
    s.set_workspace(WorkspaceSession {
        root: "/known".into(),
        last_visit: 1_000_000,
        ..Default::default()
    });
    // `now - i64::MIN` overflows: "/unknown" has no score and goes last,
    // after even the oldest known workspace.
    let order = s.frecency_ordered(2_000_000);
    assert_eq!(order.last().map(String::as_str), Some("/unknown"));
    assert_eq!(order.len(), 3);
    assert!(matches!(PaneNode::default(), PaneNode::Leaf(0)));
    // `load_existing` never creates files and always returns a valid Session.
    let _ = Session::load_existing();
}
