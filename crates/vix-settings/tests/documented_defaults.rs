//! The defaults printed in `docs/configuration` and in this crate's spec are the
//! ones `Settings::default()` has (T1148): the tables, and the example
//! `config.toml` beside them. The pages are read when the test runs, since a
//! published crate does not carry the repository's `docs/`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::collections::BTreeSet;
use std::path::Path;

use toml::{Table, Value};
use vix_settings::Settings;

/// Rows whose default cell is a description rather than a value.
const DESCRIBED: [&str; 5] = [
    "hl7",
    "http",
    "im",
    "org_capture_templates",
    "read_only_paths",
];

fn defaults() -> Table {
    toml::from_str(&toml::to_string(&Settings::default()).unwrap()).unwrap()
}

fn page(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The cells of a Markdown table row; `\|` is a literal bar.
fn cells(row: &str) -> Vec<String> {
    let bar = '\u{1}';
    row.trim()
        .trim_start_matches('|')
        .trim_end_matches('|')
        .replace("\\|", &bar.to_string())
        .split('|')
        .map(|cell| cell.trim().replace(bar, "|"))
        .collect()
}

/// What the first code span of `cell` holds.
fn code(cell: &str) -> Option<&str> {
    cell.strip_prefix('`')?.split('`').next()
}

/// `(key, default cell)` of every row of every table with a Default column.
fn documented(text: &str) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut column = None;
    for line in text.lines() {
        if !line.starts_with('|') {
            column = None;
            continue;
        }
        let cells = cells(line);
        match column {
            None => column = Some(cells.iter().position(|c| c == "Default")),
            Some(Some(at)) => {
                if let Some(key) = code(&cells[0]) {
                    let key = key.trim_matches(['[', ']']).to_owned();
                    rows.push((key, cells[at].clone()));
                }
            }
            Some(None) => {}
        }
    }
    rows
}

/// Whether the documented `cell` says `actual`. A string may be written with
/// its quotes or without.
fn says(cell: &str, actual: &Value) -> bool {
    let Some(shown) = code(cell) else {
        return false;
    };
    if let Value::String(text) = actual
        && text == shown
    {
        return true;
    }
    toml::from_str::<Table>(&format!("v = {shown}")).is_ok_and(|t| &t["v"] == actual)
}

/// What `page` gets wrong, one line per setting.
fn wrong(rows: &[(String, String)], defaults: &Table) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut wrong = Vec::new();
    for (key, cell) in rows {
        if !seen.insert(key) {
            wrong.push(format!("{key}: listed twice"));
        }
        match defaults.get(key) {
            None => wrong.push(format!("{key}: no such setting")),
            Some(_) if DESCRIBED.contains(&key.as_str()) => {}
            Some(actual) if says(cell, actual) => {}
            Some(actual) => wrong.push(format!("{key}: documented {cell}, is {actual}")),
        }
    }
    wrong
}

#[test]
fn the_table_reader_reads_quotes_bars_and_section_keys() {
    let table = "| Key | Type | Default |\n| --- | --- | --- |\n\
        | `a` | int | `1` |\n| `[b]` | string | `\"x \\| y\"` |\n\
        | `c` | string | `bare` (unset) |\n| `d` | bool | `true` |\n";
    let rows = documented(table);
    assert_eq!(rows.len(), 4, "{rows:?}");
    let actual: Table = toml::from_str("a = 2\nb = 'x | y'\nc = 'bare'\nd = true").unwrap();
    assert_eq!(wrong(&rows, &actual), ["a: documented `1`, is 2"]);
}

#[test]
fn the_configuration_guide_lists_the_real_defaults() {
    let rows = documented(&page("docs/configuration/index.md"));
    assert!(rows.len() > 100, "only {} rows were read", rows.len());
    let wrong = wrong(&rows, &defaults());
    assert!(
        wrong.is_empty(),
        "docs/configuration:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_settings_spec_lists_the_real_defaults() {
    let rows = documented(&page("crates/vix-settings/spec/index.md"));
    assert!(rows.len() > 40, "only {} rows were read", rows.len());
    let wrong = wrong(&rows, &defaults());
    assert!(wrong.is_empty(), "the settings spec:\n{}", wrong.join("\n"));
}

#[test]
fn the_example_config_shows_the_real_defaults() {
    let text = page("docs/configuration/index.md");
    let example = text
        .split_once("Example `config.toml`:")
        .and_then(|(_, rest)| rest.split_once("```toml\n"))
        .and_then(|(_, rest)| rest.split_once("```"))
        .expect("the guide has an example")
        .0;
    let example: Table = toml::from_str(example).unwrap();
    assert!(example.len() > 20, "{example:?}");
    let defaults = defaults();
    let wrong: Vec<String> = example
        .iter()
        // One server is shown, to show an entry's shape.
        .filter(|(key, value)| *key != "lsp_servers" && defaults.get(*key) != Some(value))
        .map(|(key, value)| format!("{key}: shown {value}, is {:?}", defaults.get(key)))
        .collect();
    assert!(
        wrong.is_empty(),
        "the example config:\n{}",
        wrong.join("\n")
    );
}
