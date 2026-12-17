//! Export Selected Rows to a file (T1052), from each grid: the seeded name,
//! CSV and TSV content and quoting, the overwrite question, Messages.

use std::path::Path;

use vix_data_grid::GridControl;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::cov4::{app_at, temp};
use crate::app::edit_surface::EditSlot;
use crate::app::{App, ConfirmKind, PromptKind};

/// A project holding `name` with `text`, opened and shown by `action`.
fn opened(tag: &str, name: &str, text: &str, action: &str) -> App {
    let root = temp(tag);
    let file = root.join(name);
    std::fs::write(&file, text).unwrap();
    let mut app = app_at(&root);
    app.open_initial(&file);
    app.run_action(action);
    app
}

/// The open prompt's input, when it is the export prompt.
fn export_seed(app: &App) -> String {
    let prompt = app.prompt.as_ref().expect("the export prompt is open");
    assert_eq!(prompt.kind, PromptKind::GridExport);
    prompt.input.clone()
}

/// Answer the open prompt with `input`.
fn answer(app: &mut App, input: &str) {
    app.prompt.as_mut().unwrap().input = input.to_string();
    app.accept_prompt();
}

fn press(app: &mut App, c: char) {
    app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

const PEOPLE: &str = "name,note\nada,\"a, b\"\nbob,\"say \"\"hi\"\"\"\ncyd,\"tab\there\"\n";

/// `PEOPLE` as exported: RFC 4180 quotes a comma and a quote, not a tab.
const EXPORTED: &str = "name,note\nada,\"a, b\"\nbob,\"say \"\"hi\"\"\"\ncyd,tab\there\n";

#[test]
fn the_table_editor_exports_csv_and_tsv_to_the_seeded_name() {
    let mut app = opened("t1049-csv", "people.csv", PEOPLE, "tools.edit_table");
    app.run_action("grid.select_all");
    app.run_action("grid.export_rows");
    assert_eq!(export_seed(&app), "people-rows.csv");
    answer(&mut app, "people-rows.csv");
    let csv = app.root.join("people-rows.csv");
    assert_eq!(read(&csv), EXPORTED, "RFC 4180 quoting, the header first");
    let note = t!("msg.grid_exported_file", path = csv.display(), count = 3).to_string();
    assert_eq!(app.messages.items.last().unwrap().text, note);
    assert!(app.edit.edit_table().is_some(), "the grid stays open");
    // A taken name is numbered; a .tsv name writes TSV.
    app.run_action("grid.export_rows");
    assert_eq!(export_seed(&app), "people-rows-2.csv");
    answer(&mut app, "people.TSV");
    assert_eq!(
        read(&app.root.join("people.TSV")),
        "name\tnote\nada\ta, b\nbob\tsay \"hi\"\ncyd\ttab here\n"
    );
    // The old behavior is its own action.
    let tabs = app.editor.tabs.len();
    app.run_action("grid.export_rows_tab");
    assert_eq!(app.editor.tabs.len(), tabs + 1);
}

#[test]
fn an_existing_file_is_replaced_only_after_a_yes() {
    let mut app = opened("t1049-overwrite", "people.csv", PEOPLE, "tools.edit_table");
    let target = app.root.join("kept.csv");
    std::fs::write(&target, "old\n").unwrap();
    app.run_action("grid.select_all");
    app.run_action("grid.export_rows");
    // The question sits over the Table Editor and takes the keys typed.
    let top = app.open_overlays().last().map(|o| o.id);
    assert_eq!(top, Some(crate::app::overlays::OverlayId::GridQuestion));
    app.prompt.as_mut().unwrap().input.clear();
    for c in "kept.csv".chars() {
        press(&mut app, c);
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let confirm = app.confirm.as_ref().expect("asks first");
    assert_eq!(confirm.kind, ConfirmKind::GridExportOverwrite);
    press(&mut app, 'n');
    assert!(app.confirm.is_none());
    assert_eq!(read(&target), "old\n", "n writes nothing");
    assert_eq!(app.status, t!("status.grid_export_cancelled").to_string());
    app.run_action("grid.export_rows");
    answer(&mut app, "kept.csv");
    press(&mut app, 'y');
    assert_eq!(read(&target), EXPORTED, "y replaces it");
    // An empty answer writes nothing.
    app.run_action("grid.export_rows");
    answer(&mut app, "  ");
    assert_eq!(app.status, t!("status.grid_export_cancelled").to_string());
}

#[test]
fn read_only_paths_and_read_only_folders_are_refused() {
    let mut app = opened("t1052-read-only", "people.csv", PEOPLE, "tools.edit_table");
    app.editor.read_only_paths = vix_fileops::PathPatterns::new(&["**/locked/**"]);
    std::fs::create_dir(app.root.join("locked")).unwrap();
    app.run_action("grid.select_all");
    app.run_action("grid.export_rows");
    answer(&mut app, "locked/out.csv");
    let target = app.root.join("locked/out.csv");
    assert!(!target.exists(), "nothing written under read_only_paths");
    let note = t!("msg.replace_read_only_skipped", path = target.display()).to_string();
    assert_eq!(app.messages.items.last().unwrap().text, note);
    assert_eq!(app.status, note);
    assert!(app.confirm.is_none());
    // A folder the user cannot write to is refused the same way.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = app.root.join("sealed");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        app.run_action("grid.export_rows");
        answer(&mut app, "sealed/out.csv");
        let target = dir.join("out.csv");
        let refused = t!("msg.replace_read_only_skipped", path = target.display()).to_string();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!target.exists());
        assert_eq!(app.status, refused);
    }
}

#[test]
fn column_view_exports_its_rows_named_after_the_org_file() {
    let org = "#+COLUMNS: %25ITEM %TODO\n* TODO Task, one\n* Other\n";
    let mut app = opened("t1049-columns", "plan.org", org, "org.column_view");
    let header = app.edit.column_view().expect("column view").headers();
    app.run_action("grid.export_rows");
    assert_eq!(export_seed(&app), "plan-rows.csv");
    answer(&mut app, "plan-rows.csv");
    let text = read(&app.root.join("plan-rows.csv"));
    assert!(
        text.starts_with(&vix_data_grid::csv(&header, &[])),
        "{text}"
    );
    assert!(text.contains("\"Task, one\""), "{text}");
}

#[cfg(feature = "sql")]
#[test]
fn the_results_grid_exports_its_rows_named_results() {
    let mut app = app_at(&temp("t1049-results"));
    let mut b = crate::db::Browser::new(Vec::new());
    b.view = crate::db::View::Workbench;
    b.grid.set(
        vec!["id".into(), "name".into()],
        vec![
            vec!["1".into(), "O'Hara, Ann".into()],
            vec!["2".into(), String::new()],
        ],
    );
    app.db = Some(b);
    app.run_action("grid.select_all");
    app.run_action("grid.export_rows");
    assert_eq!(export_seed(&app), "results-rows.csv");
    answer(&mut app, "results-rows.tsv");
    assert_eq!(
        read(&app.root.join("results-rows.tsv")),
        "id\tname\n1\tO'Hara, Ann\n2\t\n"
    );
}
