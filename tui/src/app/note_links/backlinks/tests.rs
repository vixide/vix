//! T1043: Markdown backlinks with unlinked mentions, linking a mention, and
//! following a link (creating the missing note) without a server, on a
//! fixture folder.

use std::fs;
use std::path::{Path, PathBuf};

use vix_input::KeyCode;

use crate::app::cov4::{app_at, app_with, code, temp};
use crate::app::{App, PromptKind};
use crate::settings::Settings;

/// The fixture folder: `Topic.md` linked from `Home.md` and mentioned in
/// `sub/Journal.md`.
fn fixture(tag: &str) -> PathBuf {
    let dir = temp(tag);
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(
        dir.join("Home.md"),
        "# Home\n\nSee [[Topic#Details]] and [[New Idea]].\n[same](#home) [[Topic#^b1]]\n",
    )
    .unwrap();
    fs::write(
        dir.join("Topic.md"),
        "# Topic\n\n## Details\n\nA paragraph. ^b1\n",
    )
    .unwrap();
    fs::write(
        dir.join("sub/Journal.md"),
        "# Journal\n\nToday I worked on the topic again.\n`Topic` in code is not a mention.\n",
    )
    .unwrap();
    dir
}

/// Put the active tab's cursor on the first byte of `needle`.
fn cursor_on(app: &mut App, needle: &str) {
    let tab = app.editor.active_tab_mut().unwrap();
    let text = tab.text();
    let byte = text.find(needle).unwrap();
    let ch = text.get(..byte).unwrap().chars().count();
    tab.editor.set_cursor(ch);
}

fn active(app: &App) -> PathBuf {
    app.editor.active_tab().unwrap().path.clone().unwrap()
}

fn line(app: &App) -> usize {
    app.editor.active_tab().unwrap().editor.cursor_line()
}

#[test]
fn backlinks_list_linked_then_unlinked_references() {
    let dir = fixture("t1043-backlinks");
    let mut app = app_at(&dir);
    app.open_path(&dir.join("Topic.md"), false);
    app.run_action("notes.backlinks");
    let ps = app.workspace_search.as_ref().expect("results list");
    let shown: Vec<&str> = ps.hits.iter().map(|h| h.display.as_str()).collect();
    let text = "See [[Topic#Details]] and [[New Idea]].";
    let same = "[same](#home) [[Topic#^b1]]";
    let mention = "Today I worked on the topic again.";
    assert_eq!(
        shown,
        vec![
            format!("Home.md:3: {}", t!("ui.notes_linked", text = text)),
            format!("Home.md:4: {}", t!("ui.notes_linked", text = same)),
            format!(
                "sub/Journal.md:3: {}",
                t!("ui.notes_unlinked", text = mention)
            ),
        ]
    );
    assert_eq!(
        ps.title.as_deref(),
        Some(t!("ui.results_note_backlinks", title = "Topic").as_ref())
    );

    // Enter on the unlinked mention, then link it.
    let hit = ps.hits.get(2).unwrap();
    assert_eq!((hit.line, hit.col), (3, 23));
    {
        let ps = app.workspace_search.as_mut().unwrap();
        ps.down();
        ps.down();
    }
    app.on_key(code(KeyCode::Enter));
    assert_eq!(active(&app), dir.join("sub/Journal.md"));
    app.run_action("notes.link_mention");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "# Journal\n\nToday I worked on the [[Topic|topic]] again.\n`Topic` in code is not a mention.\n"
    );
    assert!(app.editor.active_tab().unwrap().dirty);

    // No mention under the cursor; not a note.
    cursor_on(&mut app, "Today");
    app.run_action("notes.link_mention");
    assert_eq!(app.status, t!("status.notes_no_mention").to_string());
    app.editor.new_tab_with_content("plain");
    app.run_action("notes.backlinks");
    assert_eq!(app.status, t!("status.notes_not_note").to_string());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn following_links_reaches_headings_blocks_and_creates_a_missing_note() {
    let dir = fixture("t1043-follow");
    let mut app = app_at(&dir);
    app.open_path(&dir.join("Home.md"), false);

    cursor_on(&mut app, "Topic#Details");
    app.run_action("nav.goto_definition");
    assert_eq!(active(&app), dir.join("Topic.md"));
    assert_eq!(line(&app), 2);

    app.open_path(&dir.join("Home.md"), false);
    cursor_on(&mut app, "Topic#^b1");
    app.run_action("nav.goto_definition");
    assert_eq!((active(&app), line(&app)), (dir.join("Topic.md"), 4));

    app.open_path(&dir.join("Home.md"), false);
    cursor_on(&mut app, "(#home)");
    app.run_action("nav.goto_definition");
    assert_eq!((active(&app), line(&app)), (dir.join("Home.md"), 0));

    // A missing note: a prompt seeded with its path; Enter creates it.
    cursor_on(&mut app, "New Idea");
    app.run_action("nav.goto_definition");
    let prompt = app.prompt.as_ref().expect("create prompt");
    assert_eq!(prompt.kind, PromptKind::NoteCreate);
    assert_eq!(prompt.input, "New Idea.md");
    app.on_key(code(KeyCode::Enter));
    let created = dir.join("New Idea.md");
    assert_eq!(fs::read_to_string(&created).unwrap(), "# New Idea\n");
    assert_eq!(active(&app), created);
    assert_eq!(
        app.status,
        t!("status.note_created", path = "New Idea.md").to_string()
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_read_only_place_refuses_to_create_and_escape_creates_nothing() {
    let dir = fixture("t1043-readonly");
    let mut settings = Settings::default();
    settings.editor_behavior.read_only_paths = vec![format!("{}/**", dir.display())];
    let mut app = app_with(&dir, settings);
    app.open_path(&dir.join("Home.md"), false);
    cursor_on(&mut app, "New Idea");
    app.run_action("nav.goto_definition");
    assert!(app.prompt.is_none());
    assert_eq!(
        app.status,
        t!("status.notes_read_only", path = "New Idea.md").to_string()
    );

    let mut app = app_at(&dir);
    app.open_path(&dir.join("Home.md"), false);
    cursor_on(&mut app, "New Idea");
    app.run_action("nav.goto_definition");
    app.on_key(code(KeyCode::Esc));
    assert!(!Path::new(&dir.join("New Idea.md")).exists());
    fs::remove_dir_all(&dir).ok();
}
