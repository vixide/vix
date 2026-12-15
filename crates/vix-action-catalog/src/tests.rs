//! Tests for the crate root.

use super::*;

#[test]
fn every_entry_has_a_non_empty_id_and_title() {
    for a in CATALOG {
        assert_ne!(a.id, "");
        assert_ne!(a.title, "");
    }
}

#[test]
fn every_id_is_unique() {
    let mut ids: Vec<&str> = CATALOG.iter().map(|a| a.id).collect();
    let before = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), before, "duplicate action id in CATALOG");
}

#[test]
fn title_key_finds_a_known_entry() {
    assert_eq!(title_key("cursor_down"), Some("action.cursor_down"));
}

#[test]
fn title_key_is_none_for_an_unknown_id() {
    assert_eq!(title_key("no.such.action"), None);
    let a = CATALOG[0];
    assert_eq!(a.clone(), a);
    assert_ne!(format!("{a:?}"), "");
    assert!(
        dispatch_scan::every_dispatchable_action_id(std::path::Path::new("/no/such/vix/root"))
            .is_err()
    );
    // Exercise dispatch_scan error paths directly.
    let root = std::env::temp_dir().join(format!("vix-action-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let app_rs = root.join("tui/src/app.rs");
    std::fs::create_dir_all(app_rs.parent().unwrap()).unwrap();
    // Missing function.
    std::fs::write(&app_rs, "fn other() {}").unwrap();
    assert!(dispatch_scan::every_dispatchable_action_id(&root).is_err());
    // Missing open brace.
    std::fs::write(&app_rs, "fn run_action(a: &str);").unwrap();
    assert!(dispatch_scan::every_dispatchable_action_id(&root).is_err());
    // Unbalanced braces + unclosed string literal inside an arm.
    std::fs::write(
        &app_rs,
        "fn run_action() {\n\"a\" => {},\n\"unclosed => {}\n",
    )
    .unwrap();
    assert!(dispatch_scan::every_dispatchable_action_id(&root).is_err());
    // Valid braces with unclosed quote on an arm line.
    std::fs::write(&app_rs, "fn run_action() {\n\"unclosed => {}\n}").unwrap();
    let _ = dispatch_scan::every_dispatchable_action_id(&root);
    let _ = std::fs::remove_dir_all(&root);
}
