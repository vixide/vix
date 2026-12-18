//! Undo and redo for every editing action (T1026): each id `App::run_action`
//! can dispatch runs on a fresh App (in the action sweep's sandbox, see
//! `action_sweep.rs`) over a Rust buffer, once with a selection and once with
//! two carets, and each `org.` action on an Org file too. When it changed the buffer and left it active, one Undo must
//! give back the text exactly and one Redo the edited text. An action that
//! cannot is in [`KNOWN`] with the reason; the test fails on any other, and
//! on an entry of [`KNOWN`] that now passes, so the list only shrinks. A
//! new editing action is covered the day it is dispatched.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::collections::BTreeMap;
use std::path::Path;

use vix::app::AppFlags;
use vix_action_catalog::dispatch_scan::every_dispatchable_action_id;

use super::action_sweep::{
    SKIP, in_sandbox_at, make_git_history, make_workspace, new_app, workspace_root,
};

/// Editing actions whose Undo or Redo is not one exact step, with why.
const KNOWN: &[(&str, &str)] = &[];

/// The fixtures: in `main.rs`, a selection on line 2 or two bare carets;
/// for the `org.` actions, `todo.org` with the caret where the action sweep
/// puts it (a table, a list item or a heading's body).
#[derive(Clone, Copy, Debug)]
enum Fixture {
    Selection,
    TwoCarets,
    Org,
}

/// Run `id` on a fresh App with `fixture`; `None` when it did not edit the
/// active buffer, else what went wrong with Undo or Redo (empty when fine).
fn check(root: &Path, session: &Path, id: &str, fixture: Fixture) -> Option<String> {
    let mut app = new_app(root, session);
    if let Fixture::Org = fixture {
        app.open_initial(&root.join("todo.org"));
    }
    let tab = app.editor.active;
    {
        let t = app.editor.active_tab_mut()?;
        // main.rs: "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n"
        match fixture {
            Fixture::Selection => {
                t.editor.set_cursor(20);
                t.editor
                    .set_selection(Some(vix_editor_core::selection::Selection::new(16, 25)));
            }
            Fixture::TwoCarets => {
                t.editor.set_cursor(20);
                t.editor.add_caret_at(40);
            }
            Fixture::Org => {
                let line = if id.starts_with("org.table") {
                    11
                } else if id.contains("checkbox") || id.contains("list") || id.contains("item") {
                    7
                } else {
                    2
                };
                t.editor.set_cursor_line(line);
            }
        }
    }
    let before = app.editor.active_tab()?.text();
    app.run_action(id);
    app.poll_command();
    if app.flags.contains(AppFlags::SHOULD_QUIT) || app.editor.active != tab {
        return None;
    }
    let edited = app.editor.active_tab()?.text();
    if edited == before {
        return None;
    }
    // Close whatever the action opened, so Undo reaches the buffer.
    app.prompt = None;
    app.focus = vix::app::Focus::Editor;
    app.run_action("edit.undo");
    let undone = app.editor.active_tab()?.text();
    if undone != before {
        return Some(format!("one Undo gave {undone:?}, not {before:?}"));
    }
    app.run_action("edit.redo");
    let redone = app.editor.active_tab()?.text();
    if redone != edited {
        return Some(format!("one Redo gave {redone:?}, not {edited:?}"));
    }
    Some(String::new())
}

/// The sweep, in the sandboxed child.
fn undo_sweep(progress: &Path) {
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-undo-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    make_workspace(&root);
    make_git_history(&root);
    let session = base.join("session.toml");
    let ids = every_dispatchable_action_id(&workspace_root()).unwrap();
    let mut failures: BTreeMap<String, String> = BTreeMap::new();
    let mut edited = 0;
    for id in ids.iter().filter(|id| !SKIP.contains(&id.as_str())) {
        if id == "edit.undo" || id == "edit.redo" {
            continue;
        }
        let fixtures: &[Fixture] = if id.starts_with("org.") {
            &[Fixture::Selection, Fixture::TwoCarets, Fixture::Org]
        } else {
            &[Fixture::Selection, Fixture::TwoCarets]
        };
        for &fixture in fixtures {
            std::fs::write(progress, format!("{id} {fixture:?}")).unwrap();
            match check(&root, &session, id, fixture) {
                None => {}
                Some(problem) if problem.is_empty() => edited += 1,
                Some(problem) => {
                    failures
                        .entry(id.clone())
                        .or_insert(format!("{fixture:?}: {problem}"));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(edited > 50, "only {edited} action runs edited the buffer");
    let unexpected: Vec<_> = failures
        .iter()
        .filter(|(id, _)| !KNOWN.iter().any(|(k, _)| k == id))
        .collect();
    let stale: Vec<_> = KNOWN
        .iter()
        .filter(|(k, _)| !failures.contains_key(*k))
        .collect();
    assert!(
        unexpected.is_empty() && stale.is_empty(),
        "Undo/Redo not one exact step: {unexpected:#?}\nin KNOWN but fine now: {stale:#?}"
    );
}

#[test]
fn one_undo_and_one_redo_for_every_editing_action() {
    in_sandbox_at(
        module_path!(),
        "one_undo_and_one_redo_for_every_editing_action",
        undo_sweep,
    );
}
