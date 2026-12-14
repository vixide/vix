//! T1009: Org table golden cases recorded with Emacs (`scripts/org-goldens`,
//! with `crates/vix-org/tests/golden/record.el` and its `PIN`), replayed
//! through vix-org-table without it. Each case in `tests/golden/<area>/` is
//! `<name>.before.org`, `<name>.cmd` (`command:`, a 1-based `line:` and a
//! 0-based byte `col:`) and `<name>.after.org`. A case Vix does differently
//! on purpose is in [`KNOWN_DIFFS`] with the reason; an entry that names no
//! case, or whose case now matches, fails.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::path::{Path, PathBuf};

/// Cases where Vix differs from Org on purpose, with the reason.
const KNOWN_DIFFS: &[(&str, &str)] = &[
    (
        "table/sort-mixed-case",
        "Org compares with string-collate-lessp, whose order is the platform's collation (byte order on the macOS recording, capitals first); Vix sorts case-insensitively, as its spec says",
    ),
    (
        "table/align-link",
        "Org measures a link by its description when links are shown descriptively; Vix shows the markup, so it aligns by the raw text",
    ),
    (
        "table/align-wide-chars",
        "batch Emacs has no display to measure wide characters with; Vix counts a CJK character as two columns, as interactive Emacs does",
    ),
];

/// Every case's `.cmd` file, sorted.
fn cases() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut out = Vec::new();
    for area in std::fs::read_dir(&root).expect("tests/golden").flatten() {
        if area.path().is_dir() {
            for f in std::fs::read_dir(area.path()).expect("an area").flatten() {
                if f.path().extension().is_some_and(|e| e == "cmd") {
                    out.push(f.path());
                }
            }
        }
    }
    out.sort();
    out
}

/// `area/name` for a case's `.cmd` path.
fn case_name(cmd: &Path) -> String {
    let area = cmd.parent().and_then(Path::file_name).unwrap_or_default();
    let name = cmd.file_stem().unwrap_or_default();
    format!("{}/{}", area.to_string_lossy(), name.to_string_lossy())
}

/// What vix-org-table makes of `before` for `command` at the 0-based
/// `line` and byte `col`.
fn replay(command: &str, before: &str, line: usize, col: usize) -> Option<String> {
    use vix_org_table as t;
    let first = |r: Option<(String, usize)>| r.map(|(s, _)| s);
    match command {
        "table-align" => t::align(before, line),
        "table-next-field" => t::next_field(before, line, col).map(|(s, _, _)| s),
        "table-insert-row" => first(t::insert_row(before, line, false)),
        "table-insert-row-below" => first(t::insert_row(before, line, true)),
        "table-kill-row" => t::kill_row(before, line),
        "table-move-row-down" => first(t::move_row_down(before, line)),
        "table-move-row-up" => first(t::move_row_up(before, line)),
        "table-insert-hline" => t::insert_hline(before, line, false),
        "table-insert-column" => first(t::insert_column(before, line, col)),
        "table-delete-column" => first(t::delete_column(before, line, col)),
        "table-move-column-right" => first(t::move_column_right(before, line, col)),
        "table-move-column-left" => first(t::move_column_left(before, line, col)),
        "table-transpose" => t::transpose(before, line),
        "table-previous-field" => t::previous_field(before, line, col).map(|(s, _, _)| s),
        "table-next-row" => t::next_row(before, line, col).map(|(s, _, _)| s),
        "table-blank-field" => t::blank_field(before, line, col),
        "table-insert-hline-above" => t::insert_hline(before, line, true),
        "table-move-cell-up" => t::move_cell_up(before, line, col).map(|(s, _, _)| s),
        "table-move-cell-down" => t::move_cell_down(before, line, col).map(|(s, _, _)| s),
        "table-move-cell-left" => t::move_cell_left(before, line, col).map(|(s, _, _)| s),
        "table-move-cell-right" => t::move_cell_right(before, line, col).map(|(s, _, _)| s),
        sort if sort.starts_with("table-sort-") => {
            let (first, last) = t::section_range(before, line)?;
            let row = before.split('\n').nth(line)?;
            let column = row.get(..col)?.matches('|').count().saturating_sub(1);
            let kind = if sort == "table-sort-alpha" {
                t::SortKind::Alphabetic
            } else {
                t::SortKind::Numeric
            };
            t::sort_rows(
                before,
                first,
                last,
                column,
                kind,
                sort.ends_with("-reverse"),
                false,
            )
        }
        other => panic!("no replay for command {other:?}"),
    }
}

/// The value of `key` in a `.cmd` file.
fn field<'a>(spec: &'a str, key: &str) -> Option<&'a str> {
    spec.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .map(str::trim)
}

#[test]
fn vix_does_what_org_does_on_every_table_golden_case() {
    let cases = cases();
    assert!(cases.len() >= 44, "found only {} cases", cases.len());
    let mut differs = Vec::new();
    let mut known_matched = Vec::new();
    for cmd in &cases {
        let name = case_name(cmd);
        let spec = std::fs::read_to_string(cmd).expect("the .cmd");
        let before = std::fs::read_to_string(cmd.with_extension("before.org")).expect("before");
        let after = std::fs::read_to_string(cmd.with_extension("after.org")).expect("after");
        let command = field(&spec, "command").expect("a command");
        let line: usize = field(&spec, "line")
            .and_then(|l| l.parse().ok())
            .expect("a line");
        let col: usize = field(&spec, "col")
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let got = replay(command, &before, line.saturating_sub(1), col).unwrap_or(before);
        let same = got.trim_end_matches('\n') == after.trim_end_matches('\n');
        let known = KNOWN_DIFFS.iter().any(|(k, _)| *k == name);
        match (same, known) {
            (false, false) => differs.push(format!("{name}:\n--- Org\n{after}\n--- Vix\n{got}")),
            (true, true) => known_matched.push(name),
            _ => {}
        }
    }
    assert!(
        differs.is_empty(),
        "Vix differs from Org:\n{}",
        differs.join("\n")
    );
    assert!(
        known_matched.is_empty(),
        "these KNOWN_DIFFS now match Org; delete them: {known_matched:?}"
    );
    let names: Vec<String> = cases.iter().map(|c| case_name(c)).collect();
    for (k, _) in KNOWN_DIFFS {
        assert!(
            names.iter().any(|n| n == k),
            "KNOWN_DIFFS names no case: {k}"
        );
    }
}
