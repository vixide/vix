//! T1045: the notes health check on a fixture folder.

use std::fs;
use std::path::PathBuf;

use vix_input::KeyCode;

use crate::app::cov4::{app_at, code, temp};
use crate::app::{App, Focus};

/// A notes folder with one of each problem, a healthy pair and files the
/// check must leave alone.
fn fixture(tag: &str) -> PathBuf {
    let dir = temp(tag);
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(
        dir.join("Home.md"),
        "# Home\n\nSee [[Topic]] and [[Missing Note]].\n",
    )
    .unwrap();
    fs::write(
        dir.join("Topic.md"),
        "# Topic\n\n[home](Home.md) [gone](sub/gone.md) [[Home#^nothere]]\n`[[NotALink]]`\n",
    )
    .unwrap();
    fs::write(dir.join("Alone.md"), "# Alone\n\nNo links.\n").unwrap();
    fs::write(dir.join("sub/Topic copy.md"), "# topic\n\n[[Home]]\n").unwrap();
    fs::write(dir.join("readme.txt"), "[[Missing]] is not in a note\n").unwrap();
    dir
}

fn shown(app: &App) -> Vec<String> {
    app.workspace_search
        .as_ref()
        .expect("results list")
        .hits
        .iter()
        .map(|h| h.display.clone())
        .collect()
}

#[test]
fn the_health_check_lists_broken_links_orphans_and_duplicate_titles() {
    let dir = fixture("t1045-health");
    let mut app = app_at(&dir);
    app.run_action("notes.health_check");
    let ps = app.workspace_search.as_ref().expect("results list");
    assert_eq!(
        ps.title.as_deref(),
        Some(t!("ui.results_notes_health").as_ref())
    );
    let want = vec![
        format!(
            "Home.md:3: {}",
            t!("ui.notes_broken_link", link = "[[Missing Note]]")
        ),
        format!(
            "Topic.md:3: {}",
            t!("ui.notes_broken_link", link = "[gone](sub/gone.md)")
        ),
        format!(
            "Topic.md:3: {}",
            t!("ui.notes_missing_fragment", link = "[[Home#^nothere]]")
        ),
        format!("Alone.md:1: {}", t!("ui.notes_orphan", title = "Alone")),
        format!(
            "Topic.md:1: {}",
            t!("ui.notes_duplicate_title", title = "Topic", n = 2)
        ),
        format!(
            "sub/Topic copy.md:1: {}",
            t!("ui.notes_duplicate_title", title = "topic", n = 2)
        ),
    ];
    assert_eq!(shown(&app), want);
    assert_eq!(
        ps.status,
        t!("status.notes_health_n", n = 6, notes = 4).to_string()
    );

    // Enter opens the source at the line and column.
    let hit = ps.hits.get(1).unwrap();
    assert_eq!((hit.line, hit.col), (3, 17));
    app.workspace_search.as_mut().unwrap().down();
    app.on_key(code(KeyCode::Enter));
    assert!(app.workspace_search.is_none());
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.path.as_deref().unwrap().ends_with("Topic.md"));
    assert_eq!(tab.editor.cursor_line(), 2);
    assert_eq!(app.focus, Focus::Editor);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_healthy_project_and_one_without_notes_say_so() {
    let dir = temp("t1045-healthy");
    fs::write(dir.join("a.md"), "# A\n[[b]]\n").unwrap();
    fs::write(dir.join("b.md"), "# B\n[a](a.md#a)\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("notes.health_check");
    assert!(app.workspace_search.is_none());
    assert_eq!(
        app.status,
        t!("status.notes_healthy", notes = 2).to_string()
    );
    fs::remove_dir_all(&dir).ok();

    let empty = temp("t1045-empty");
    fs::write(empty.join("x.txt"), "[[a]]\n").unwrap();
    let mut app = app_at(&empty);
    app.run_action("notes.health_check");
    assert_eq!(app.status, t!("status.notes_none").to_string());
    fs::remove_dir_all(&empty).ok();
}
