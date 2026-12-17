//! The README's "Known limitations" (T1041): every item names a task, and
//! a task it names is still open. A limitation whose task is ticked is
//! fixed, so the item must go.

use std::fs;

use crate::spec_refs::repo;
use crate::task_status::{State, tasks};

/// The list items of the "Known limitations" section of `readme`, each with
/// the task ids (`T1012`) it names.
fn items(readme: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut inside = false;
    for line in readme.lines() {
        if line.starts_with("## ") {
            inside = line == "## Known limitations";
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(text) = line.strip_prefix("- ") {
            out.push((text.to_string(), Vec::new()));
        } else if let Some(last) = out.last_mut().filter(|_| line.starts_with("  ")) {
            last.0.push(' ');
            last.0.push_str(line.trim());
        }
    }
    for (text, ids) in &mut out {
        for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
            let digits = word.strip_prefix('T').unwrap_or_default();
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                ids.push(word.to_string());
            }
        }
    }
    out
}

#[test]
fn every_known_limitation_names_an_open_task() {
    let root = repo();
    let readme = fs::read_to_string(root.join("README.md")).expect("README.md");
    let tasks_md = fs::read_to_string(root.join("tasks.md")).expect("tasks.md");
    let (all, _) = tasks(&tasks_md);
    let found = items(&readme);
    assert!(
        found.len() >= 3,
        "README.md has a Known limitations list: {found:?}"
    );
    let mut problems = Vec::new();
    for (text, ids) in &found {
        if ids.is_empty() {
            problems.push(format!("names no task: {text}"));
        }
        for id in ids {
            match all.iter().find(|t| &t.id == id) {
                None => problems.push(format!("{id} is not in tasks.md: {text}")),
                Some(t) if t.state == State::Ticked => {
                    problems.push(format!(
                        "{id} is done, so this is no longer a limitation: {text}"
                    ));
                }
                Some(_) => {}
            }
        }
    }
    assert!(
        problems.is_empty(),
        "README.md Known limitations:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_item_reader_finds_ids_and_wrapped_lines() {
    let readme = "# R\n\n## Known limitations\n\n- **A** — one\n  thing (T1).\n- **B** — none.\n\n## FAQ\n- not (T9)\n";
    assert_eq!(
        items(readme),
        vec![
            (
                "**A** — one thing (T1).".to_string(),
                vec!["T1".to_string()]
            ),
            ("**B** — none.".to_string(), Vec::new()),
        ]
    );
    assert_eq!(items("# R\n"), Vec::new());
}
