//! T1044: renaming or moving a note offers to rewrite the links to it, as
//! one edit plan that one revert undoes.

use std::fs;
use std::path::{Path, PathBuf};

use vix_input::KeyCode;

use crate::app::App;
use crate::app::cov4::{app_at, code, key, temp};
use crate::app::{AppFlags, PasteOp};

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

/// A notes folder: `Old.md` linked from `index.md` and from `sub/x.md`,
/// with links in code that must stay.
fn notes(tag: &str) -> PathBuf {
    let dir = temp(tag);
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("Old.md"), "# Old\n").unwrap();
    fs::write(
        dir.join("index.md"),
        "[[Old]] [[old#Head|label]] ![[Old#^blk]] [t](Old.md)\n`[[Old]]`\n```\n[[Old]]\n```\n",
    )
    .unwrap();
    fs::write(dir.join("sub/x.md"), "[up](../Old.md#Head)\n").unwrap();
    dir
}

/// An App on `dir` keeping its revert journal in a temp store.
fn app(dir: &Path, tag: &str) -> App {
    let mut app = app_at(dir);
    app.multi_edit.dir = Some(temp(tag));
    app
}

fn renamed_index() -> &'static str {
    "[[New]] [[New#Head|label]] ![[New#^blk]] [t](New.md)\n`[[Old]]`\n```\n[[Old]]\n```\n"
}

fn original_index() -> &'static str {
    "[[Old]] [[old#Head|label]] ![[Old#^blk]] [t](Old.md)\n`[[Old]]`\n```\n[[Old]]\n```\n"
}

#[test]
fn file_rename_updates_links_in_one_plan_and_one_revert_undoes_it() {
    let dir = notes("t1044-rename");
    let mut app = app(&dir, "t1044-rename-store");
    app.open_path(&dir.join("Old.md"), false);
    app.rename_file("New.md");
    // Nothing happens before the preview is answered.
    assert!(dir.join("Old.md").exists());
    let rc = app.replace_confirm.as_ref().expect("link preview");
    assert_eq!((rc.replaced, rc.plan.len()), (5, 2));
    assert!(app.replace_confirm_title(rc).contains('5'));
    app.on_key(key('y'));
    assert!(app.replace_confirm.is_none());
    assert!(!dir.join("Old.md").exists());
    assert_eq!(read(&dir.join("New.md")), "# Old\n");
    assert_eq!(read(&dir.join("index.md")), renamed_index());
    assert_eq!(read(&dir.join("sub/x.md")), "[up](../New.md#Head)\n");
    assert_eq!(
        app.editor.active_tab().unwrap().path.as_deref(),
        Some(dir.join("New.md").as_path())
    );

    app.run_action("lsp.revert_workspace_edit");
    assert_eq!(read(&dir.join("Old.md")), "# Old\n");
    assert!(!dir.join("New.md").exists());
    assert_eq!(read(&dir.join("index.md")), original_index());
    assert_eq!(read(&dir.join("sub/x.md")), "[up](../Old.md#Head)\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn n_renames_only_and_escape_cancels_the_rename() {
    let dir = notes("t1044-decline");
    let mut app = app(&dir, "t1044-decline-store");
    app.open_path(&dir.join("Old.md"), false);
    app.rename_file("New.md");
    app.on_key(code(KeyCode::Esc));
    assert!(app.replace_confirm.is_none());
    assert!(dir.join("Old.md").exists() && !dir.join("New.md").exists());

    app.rename_file("New.md");
    app.on_key(key('n'));
    assert!(!dir.join("Old.md").exists() && dir.join("New.md").exists());
    assert_eq!(read(&dir.join("index.md")), original_index());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_rename_with_no_links_to_it_happens_at_once() {
    let dir = temp("t1044-nolinks");
    fs::write(dir.join("Lone.md"), "alone\n").unwrap();
    fs::write(dir.join("other.md"), "[[Elsewhere]]\n").unwrap();
    let mut app = app(&dir, "t1044-nolinks-store");
    app.open_path(&dir.join("Lone.md"), false);
    app.rename_file("Solo.md");
    assert!(app.replace_confirm.is_none());
    assert!(dir.join("Solo.md").exists());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_target_taken_before_the_answer_refuses_and_changes_nothing() {
    let dir = notes("t1044-taken");
    let mut app = app(&dir, "t1044-taken-store");
    app.open_path(&dir.join("Old.md"), false);
    app.rename_file("New.md");
    fs::write(dir.join("New.md"), "someone else\n").unwrap();
    app.on_key(key('y'));
    assert_eq!(read(&dir.join("Old.md")), "# Old\n");
    assert_eq!(read(&dir.join("New.md")), "someone else\n");
    assert_eq!(read(&dir.join("index.md")), original_index());
    fs::remove_dir_all(&dir).ok();
}

/// Cut `src` in the explorer and paste it into `target`.
fn cut_paste(app: &mut App, src: &Path, target: &Path) {
    app.clip = vec![src.to_path_buf()];
    app.flags.insert(AppFlags::CLIP_CUT);
    app.paste = Some(PasteOp {
        target: target.to_path_buf(),
        cut: true,
        queue: vec![src.to_path_buf()].into(),
        overwrite_all: false,
        skip_all: false,
        conflict: None,
    });
    app.process_paste();
}

#[test]
fn an_explorer_move_to_another_folder_updates_links_and_reverts_with_them() {
    let dir = notes("t1044-paste");
    fs::create_dir_all(dir.join("archive/deep")).unwrap();
    let mut app = app(&dir, "t1044-paste-store");
    cut_paste(&mut app, &dir.join("Old.md"), &dir.join("archive/deep"));
    // The move is made; the links wait for the answer.
    assert!(dir.join("archive/deep/Old.md").exists());
    assert_eq!(read(&dir.join("index.md")), original_index());
    assert!(app.replace_confirm.is_some(), "link preview");
    app.on_key(key('y'));
    // The bare wiki links stay bare (the name is still unique); paths follow.
    assert_eq!(
        read(&dir.join("index.md")),
        original_index().replace("[t](Old.md)", "[t](archive/deep/Old.md)")
    );
    assert_eq!(
        read(&dir.join("sub/x.md")),
        "[up](../archive/deep/Old.md#Head)\n"
    );

    app.run_action("lsp.revert_workspace_edit");
    assert!(dir.join("Old.md").exists());
    assert!(!dir.join("archive/deep/Old.md").exists());
    assert_eq!(read(&dir.join("index.md")), original_index());
    assert_eq!(read(&dir.join("sub/x.md")), "[up](../Old.md#Head)\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_folder_move_updates_links_into_it_and_out_of_it() {
    let dir = notes("t1044-folder");
    fs::create_dir_all(dir.join("box")).unwrap();
    let mut app = app(&dir, "t1044-folder-store");
    cut_paste(&mut app, &dir.join("sub"), &dir.join("box"));
    assert!(dir.join("box/sub/x.md").exists());
    app.on_key(key('y'));
    assert_eq!(read(&dir.join("box/sub/x.md")), "[up](../../Old.md#Head)\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn declining_after_a_move_leaves_the_links() {
    let dir = notes("t1044-leave");
    fs::create_dir_all(dir.join("a")).unwrap();
    let mut app = app(&dir, "t1044-leave-store");
    cut_paste(&mut app, &dir.join("Old.md"), &dir.join("a"));
    app.on_key(key('n'));
    assert!(dir.join("a/Old.md").exists());
    assert_eq!(read(&dir.join("index.md")), original_index());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_edit_directory_rename_offers_the_link_update() {
    let dir = notes("t1044-diredit");
    let mut app = app(&dir, "t1044-diredit-store");
    app.open_path(&dir.join("index.md"), false);
    app.run_action("explorer.edit_directory");
    let listing = app.editor.active_tab().unwrap().text();
    let tab = app.editor.active_tab_mut().unwrap();
    tab.editor.set_content(&listing.replace("Old.md", "New.md"));
    tab.dirty = true;
    app.run_action("file.save");
    app.on_key(key('y'));
    assert!(dir.join("New.md").exists());
    assert!(app.replace_confirm.is_some(), "link preview");
    app.on_key(key('y'));
    assert_eq!(read(&dir.join("index.md")), renamed_index());
    assert_eq!(read(&dir.join("sub/x.md")), "[up](../New.md#Head)\n");
    app.run_action("lsp.revert_workspace_edit");
    assert!(dir.join("Old.md").exists() && !dir.join("New.md").exists());
    assert_eq!(read(&dir.join("index.md")), original_index());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn net_moves_drop_temporary_names() {
    let p = |s: &str| PathBuf::from(s);
    let steps = [(p("a"), p("t")), (p("b"), p("a")), (p("t"), p("b"))];
    assert_eq!(
        super::net_moves(&steps),
        [(p("a"), p("b")), (p("b"), p("a"))]
    );
    assert_eq!(super::net_moves(&[(p("a"), p("b")), (p("b"), p("a"))]), []);
}
