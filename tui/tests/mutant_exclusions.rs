//! Each exclusion in `.cargo/mutants.toml` is pinned to a line and column, so
//! an edit above it silently turns it into a pattern that matches nothing
//! (T1148). This checks every entry still points at the code it names.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Why `entry` no longer matches `source`, or `None` when it does.
fn stale(entry: &str, source: &str) -> Option<String> {
    let function = entry.rsplit_once(" in ").map(|(_, f)| f);
    // `path.*replace …`: not pinned, so the function only has to be there.
    let Some((_, rest)) = entry.split_once(".rs:") else {
        let name = function.or_else(|| entry.split_whitespace().nth(2))?;
        return (!source.contains(&format!("fn {name}"))).then(|| format!("no fn {name}"));
    };
    let mut parts = rest.splitn(3, ':');
    let line: usize = parts.next()?.parse().ok()?;
    let column: usize = parts.next()?.parse().ok()?;
    let what = parts.next()?.trim().strip_prefix("replace ")?;
    let lines: Vec<&str> = source.lines().collect();
    let text = lines.get(line.checked_sub(1)?).copied().unwrap_or_default();
    let at: String = text.chars().skip(column.saturating_sub(1)).collect();
    let (old, _) = what.split_once(" with ")?;
    // `Type::name -> T` replaces a whole body; anything else is an operator.
    let (name, operator) = match old.split_once(" -> ") {
        Some((path, _)) => (path.rsplit("::").next()?, None),
        None => (function?, Some(old.replace('\\', ""))),
    };
    if let Some(operator) = operator
        && !at.starts_with(&operator)
    {
        return Some(format!(
            "line {line} column {column} is not `{operator}`: {text}"
        ));
    }
    let enclosing = lines
        .iter()
        .take(line)
        .rev()
        .find_map(|l| l.split_once("fn ").map(|(_, f)| f));
    (!enclosing.is_some_and(|f| f.starts_with(name)))
        .then(|| format!("line {line} is not in fn {name}"))
}

#[test]
fn a_moved_line_or_function_is_reported() {
    let source = "fn a() {\n    if x > y {}\n}\n";
    assert_eq!(
        stale("c/src/lib.rs:2:10: replace > with >= in a", source),
        None
    );
    assert!(stale("c/src/lib.rs:1:10: replace > with >= in a", source).is_some());
    assert!(stale("c/src/lib.rs:2:10: replace > with >= in b", source).is_some());
    assert_eq!(stale("c/src/lib.rs.*replace < with <= in a", source), None);
    assert!(stale("c/src/lib.rs.*replace < with <= in gone", source).is_some());
}

#[test]
fn every_mutation_exclusion_still_points_at_its_code() {
    let text = std::fs::read_to_string(root().join(".cargo/mutants.toml")).unwrap();
    let config: toml::Table = toml::from_str(&text).unwrap();
    let entries = config["exclude_re"].as_array().unwrap();
    assert_ne!(entries.len(), 0);
    let mut bad = Vec::new();
    for entry in entries {
        let entry = entry.as_str().unwrap();
        let file = entry
            .split_once(".rs")
            .map(|(f, _)| format!("crates/{f}.rs"));
        let file = file.unwrap_or_else(|| panic!("no file in {entry}"));
        let source =
            std::fs::read_to_string(root().join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        if let Some(why) = stale(entry, &source) {
            bad.push(format!("{entry}\n    {why}"));
        }
    }
    assert!(
        bad.is_empty(),
        "update .cargo/mutants.toml:\n{}",
        bad.join("\n")
    );
}
