//! T1046: every multi-file change is recorded and can be reverted, after a
//! restart too; a file changed since the edit stops the revert and is named.

use std::fs;
use std::path::Path;

use vix_edit_plan::{Change, EditPlan, FileOp, Fingerprint};
use vix_input::KeyCode;

use crate::app::App;
use crate::app::cov4::{alt, app_at, code, key, temp};
use crate::app::edit_plan::PlanMode;

fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key(key(c));
    }
}

/// An App on `dir` keeping its revert journal in `store`.
fn app_with_store(dir: &Path, store: &Path) -> App {
    let mut app = app_at(dir);
    app.multi_edit.dir = Some(store.to_path_buf());
    app
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

/// Replace `from` with `to` in every file through Replace in Files.
fn replace_in_files(app: &mut App, from: &str, to: &str) {
    app.run_action("search.workspace_replace");
    type_str(app, from);
    app.on_key(code(KeyCode::Tab));
    type_str(app, to);
    app.on_key(code(KeyCode::Enter));
    let rc = app.replace_confirm.take().expect("preview");
    let review = app.replace_review.take().expect("review");
    app.apply_reviewed(&rc.plan, &review);
}

#[test]
fn replace_in_files_is_reverted_after_a_restart() {
    let dir = temp("t1046-text");
    let store = temp("t1046-text-store");
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    fs::write(&a, "beta one\n").unwrap();
    fs::write(&b, "beta two\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    replace_in_files(&mut app, "beta", "Z");
    assert_eq!(read(&a), "Z one\n");
    assert_eq!(read(&b), "Z two\n");
    drop(app);

    // A fresh App reads the journal the first one left.
    let mut app = app_with_store(&dir, &store);
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&a), "beta one\n");
    assert_eq!(read(&b), "beta two\n");
    assert_eq!(
        app.status,
        t!("status.workspace_edit_reverted", n = 2).to_string()
    );
    // Consumed: nothing more to revert, in this session or the next.
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(
        app.status,
        t!("status.workspace_edit_revert_none").to_string()
    );
    let mut app = app_with_store(&dir, &store);
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(
        app.status,
        t!("status.workspace_edit_revert_none").to_string()
    );
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

#[test]
fn structural_replace_is_recorded_and_reverted() {
    let dir = temp("t1046-structural");
    let store = temp("t1046-structural-store");
    let a = dir.join("a.txt");
    fs::write(&a, "add(1, 2);\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    app.run_action("edit.structural_replace_workspace");
    type_str(&mut app, "add($X, $Y)");
    app.on_key(code(KeyCode::Enter));
    type_str(&mut app, "sum($X, $Y)");
    app.on_key(code(KeyCode::Enter));
    let rc = app.replace_confirm.take().expect("preview");
    let review = app.replace_review.take().expect("review");
    app.apply_reviewed(&rc.plan, &review);
    assert_eq!(read(&a), "sum(1, 2);\n");
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&a), "add(1, 2);\n");
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

#[test]
fn editable_search_results_are_recorded_and_reverted() {
    let dir = temp("t1046-results");
    let store = temp("t1046-results-store");
    let a = dir.join("a.txt");
    fs::write(&a, "needle line\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    app.run_action("search.workspace");
    type_str(&mut app, "needle");
    app.wait_for_workspace_search();
    app.on_key(alt('e'));
    let content = app.editor.active_tab().unwrap().text();
    let end = content.lines().next().unwrap().chars().count();
    app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
    type_str(&mut app, " EDITED");
    assert!(app.plan_wgrep_confirm(None), "{}", app.status);
    let wc = app.wgrep_confirm.take().expect("confirm");
    let review = app.wgrep_review.take().expect("review");
    app.apply_reviewed(&wc.plan, &review);
    assert_eq!(read(&a), "needle line EDITED\n");
    let mut app = app_with_store(&dir, &store);
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&a), "needle line\n");
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

#[test]
fn a_language_server_edit_is_reverted_after_a_restart() {
    use crate::lsp_core::{Position, Range};
    let dir = temp("t1046-lsp");
    let store = temp("t1046-lsp-store");
    let b = dir.join("b.rs");
    fs::write(&b, "let x = 1;\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    let at = |character| Position { line: 0, character };
    let range = Range {
        start: at(4),
        end: at(5),
    };
    let out = app.apply_workspace_edit(&[(b.clone(), vec![(range, "y".to_string())])]);
    assert_eq!(out.changed_paths(), [b.as_path()]);
    assert_eq!(read(&b), "let y = 1;\n");
    let mut app = app_with_store(&dir, &store);
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&b), "let x = 1;\n");
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

/// A file changed since the edit stops the whole revert: it is named, the
/// other files keep the edit, and the change stays recorded, so the revert
/// works once that file is back as the edit left it.
#[test]
fn a_file_changed_since_the_edit_is_refused_and_named() {
    let dir = temp("t1046-changed");
    let store = temp("t1046-changed-store");
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    fs::write(&a, "beta one\n").unwrap();
    fs::write(&b, "beta two\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    replace_in_files(&mut app, "beta", "Z");
    fs::write(&b, "Z two\nmore\n").unwrap();

    let mut app = app_with_store(&dir, &store);
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&a), "Z one\n", "nothing is reverted");
    assert_eq!(read(&b), "Z two\nmore\n");
    assert!(
        app.status.contains("b.txt") && !app.status.contains("a.txt"),
        "{}",
        app.status
    );
    let reason = t!("msg.multi_edit_reason_changed").to_string();
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| m.text.contains("b.txt") && m.text.contains(&reason)),
        "the reason is in Messages"
    );

    fs::write(&b, "Z two\n").unwrap();
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&a), "beta one\n");
    assert_eq!(read(&b), "beta two\n");
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

/// A change larger than the cap is applied but not recorded: Messages says
/// so, and the older change is no longer revertible in its place.
#[test]
fn a_change_over_the_cap_cannot_be_reverted_and_says_so() {
    let dir = temp("t1046-cap");
    let store = temp("t1046-cap-store");
    let a = dir.join("a.txt");
    fs::write(&a, "beta\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    replace_in_files(&mut app, "beta", "gamma");
    let journal = vix_undo_store::revert_journal::JournalStore::at(store.clone());
    assert!(journal.load(&app.session_key()).is_some(), "recorded");

    app.multi_edit.cap = Some(64);
    fs::write(&a, format!("gamma\n{}\n", "x".repeat(200))).unwrap();
    replace_in_files(&mut app, "gamma", "delta");
    assert!(read(&a).starts_with("delta\n"), "the change is applied");
    let note = t!("msg.multi_edit_too_large", mib = 0).to_string();
    assert!(
        app.messages.items.iter().any(|m| m.text == note),
        "Messages says it cannot be reverted"
    );
    assert!(
        journal.load(&app.session_key()).is_none(),
        "the older one is gone"
    );
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(
        app.status,
        t!("status.workspace_edit_revert_none").to_string()
    );
    assert!(read(&a).starts_with("delta\n"));
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

/// Creates, renames and deletes a plan performs are reverted too, last
/// first, including a file a rename overwrote and an edit before a rename.
#[test]
fn creates_renames_and_deletes_are_reverted() {
    let dir = temp("t1046-ops");
    let store = temp("t1046-ops-store");
    let note = dir.join("note.md");
    let moved = dir.join("moved.md");
    let gone = dir.join("gone.md");
    let fresh = dir.join("sub").join("fresh.md");
    let taken = dir.join("taken.md");
    fs::write(&note, "old note\n").unwrap();
    fs::write(&gone, "gone text\n").unwrap();
    fs::write(&taken, "taken text\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    let plan: EditPlan = [
        FileOp::edit(
            note.clone(),
            Some(Fingerprint::of("old note\n")),
            Change::Whole("new note\n".into()),
        ),
        FileOp::rename(note.clone(), moved.clone(), false),
        FileOp::delete(gone.clone(), None),
        FileOp::create(fresh.clone(), "fresh\n", false),
        FileOp::rename(moved.clone(), taken.clone(), true),
    ]
    .into_iter()
    .collect();
    let (out, steps) = app.apply_plan(&plan, PlanMode::Review);
    assert!(out.skipped().next().is_none(), "{out:?}");
    assert_eq!(steps.len(), 6, "{steps:?}");
    assert_eq!(read(&taken), "new note\n");
    assert!(!note.exists() && !gone.exists() && !moved.exists());

    let mut app = app_with_store(&dir, &store);
    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&note), "old note\n", "{}", app.status);
    assert_eq!(read(&gone), "gone text\n");
    assert_eq!(read(&taken), "taken text\n");
    assert!(!fresh.exists() && !moved.exists());
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}

/// An old path taken again since a rename stops the revert and is named.
#[test]
fn a_rename_whose_old_path_is_taken_is_refused() {
    let dir = temp("t1046-rename-taken");
    let store = temp("t1046-rename-taken-store");
    let (from, to) = (dir.join("a.md"), dir.join("b.md"));
    fs::write(&from, "a\n").unwrap();
    let mut app = app_with_store(&dir, &store);
    let plan: EditPlan = std::iter::once(FileOp::rename(from.clone(), to.clone(), false)).collect();
    app.apply_plan(&plan, PlanMode::Review);
    fs::write(&from, "another\n").unwrap();
    app.run_action("lsp.revert_workspace_edit");
    assert!(app.status.contains("a.md"), "{}", app.status);
    assert_eq!(read(&from), "another\n");
    assert_eq!(read(&to), "a\n");
    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&store).ok();
}
