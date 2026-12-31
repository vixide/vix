//! Writing one snippet into a snippet file keeps what else the file holds
//! (T1141).

#![allow(clippy::unwrap_used, reason = "tests fail loudly on a broken fixture")]

use std::path::PathBuf;

use vix_snippets::{Scope, Snippet, add_to_file, load_file};

fn snippet_file(tag: &str) -> PathBuf {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-snippets-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("snippets.json")
}

fn new_snippet() -> Snippet {
    Snippet {
        name: "new".to_string(),
        prefixes: vec!["new".to_string()],
        body: "n".to_string(),
        description: String::new(),
        scope: Scope::Global,
    }
}

#[test]
fn adding_keeps_every_entry_as_written() {
    let path = snippet_file("keeps");
    let before = r#"{"Old": {"body": "o", "scope": "rust"}, "No body": {"prefix": "x"}}"#;
    std::fs::write(&path, before).unwrap();

    add_to_file(&path, &new_snippet()).unwrap();

    let after: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(after["Old"]["scope"], "rust", "a field Vix does not read");
    assert_eq!(after["No body"]["prefix"], "x", "an entry Vix skips");
    assert_eq!(after["new"]["body"][0], "n");
}

#[test]
fn adding_to_a_file_that_does_not_parse_leaves_it_alone() {
    let path = snippet_file("comment");
    for before in ["// mine\n{\"Old\": {\"body\": \"o\"}}", "[1]", "{"] {
        std::fs::write(&path, before).unwrap();
        assert!(add_to_file(&path, &new_snippet()).is_err(), "{before}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }
}

#[test]
fn adding_creates_a_missing_file() {
    let path = snippet_file("missing").with_file_name("new.json");
    add_to_file(&path, &new_snippet()).unwrap();
    let loaded = load_file(&path, &Scope::Global);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name, "new");
}
