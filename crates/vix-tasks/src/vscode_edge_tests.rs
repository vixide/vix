//! Edges of the VS Code import a mutation pass found untested.

use super::*;

#[test]
fn a_preview_with_only_debug_targets_is_not_empty() {
    assert!(Preview::default().is_empty());
    let launch = r#"{ "version": "0.2.0", "configurations": [
      { "name": "server", "type": "lldb", "request": "launch", "program": "/bin/true" } ] }"#;
    let p = preview(None, Some(launch), &[], &[], &["lldb".to_string()]);
    assert!(p.configs.is_empty() && !p.targets.is_empty(), "{p:?}");
    assert!(!p.is_empty());
}

#[test]
fn a_task_may_depend_on_one_task_by_name() {
    let tasks = r#"{ "version": "2.0.0", "tasks": [
      { "label": "build", "type": "shell", "command": "make" },
      { "label": "all", "dependsOn": "build" } ] }"#;
    let p = preview(Some(tasks), None, &[], &[], &[]);
    let names: Vec<&str> = p.configs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["build", "all"]);
}

#[test]
fn env_keys_are_bare_only_when_plain() {
    let mut s = String::new();
    let env: BTreeMap<String, String> = [("A-b_1", "x"), ("a b", "y"), ("", "z")]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    env_line(&mut s, &env);
    assert!(s.contains("A-b_1 = \"x\""), "{s}");
    assert!(s.contains("\"a b\" = \"y\""), "{s}");
    assert!(s.contains("\"\" = \"z\""), "{s}");
}

#[test]
fn block_comments_end_at_star_slash_and_keep_their_line_breaks() {
    assert_eq!(strip_jsonc("a/* x*y/z */b"), "ab");
    assert_eq!(strip_jsonc("a/*\n*/b"), "a\nb");
}
