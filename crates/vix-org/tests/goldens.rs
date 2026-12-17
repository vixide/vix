//! T1009: Org golden cases recorded with Emacs, replayed through vix-org
//! without it. Each case in `tests/golden/<area>/` is `<name>.before.org`,
//! `<name>.cmd` (`command: <name>`, `line: <1-based line>`) and
//! `<name>.after.org`, which `scripts/org-goldens` wrote from what Org (the
//! version in `golden/PIN`) did, the clock at 2026-12-14 09:00 UTC. A case
//! Vix does differently on purpose is in [`KNOWN_DIFFS`] with the reason;
//! an entry that names no case, or whose case now matches, fails.
//!
//! A file's final newline is not compared: Org drops it when it writes a
//! note at the end of the file, and Vix keeps it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::path::{Path, PathBuf};

/// Cases where Vix differs from Org on purpose, with the reason.
const KNOWN_DIFFS: &[(&str, &str)] = &[
    (
        "statistics/nested-items",
        "Org's C-c # (org-update-statistics-cookies) refreshes only the cookies; Vix's Update Statistics also refreshes each parent checkbox, as toggling a box does in both",
    ),
    (
        "footnote/second",
        "Org puts a new definition first in the Footnotes section, above [fn:1] and with no blank line; Vix appends it, keeping the numbers in order",
    ),
    (
        "priority/up-none",
        "Org treats no priority as below the lowest, so up gives [#C]; Vix starts at org_priority_default ([#B]), as its spec says",
    ),
    (
        "priority/down-none",
        "Org treats no priority as below the lowest, so down wraps to [#A]; Vix starts at org_priority_default ([#B])",
    ),
];

/// The time `record.el` fixes the clock at, as an Org timestamp body.
const NOW: &str = "2026-12-14 Mon 09:00";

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

/// What vix-org makes of `before` for `command` at the 0-based `line`,
/// with the case's `.cmd` as `spec` for commands that take an argument.
fn replay(command: &str, spec: &str, before: &str, line: usize) -> Option<String> {
    match command {
        "set-property" => vix_org::set_property(
            before,
            line,
            field(spec, "name").unwrap_or_default(),
            field(spec, "value").unwrap_or_default(),
        ),
        "update-statistics" => Some(vix_org::update_statistics(before)),
        "refile" => {
            let target: usize = field(spec, "target")
                .and_then(|t| t.parse().ok())
                .expect("a target");
            vix_org::refile(before, line, target.saturating_sub(1)).map(|(t, _)| t)
        }
        "agenda" => replay_agenda(spec, before),
        "archive" => vix_org::archive_subtree(before, line, NOW).map(|(rest, _)| rest),
        "footnote-new" => {
            let col: usize = field(spec, "col").and_then(|c| c.parse().ok()).unwrap_or(0);
            let start: usize = before
                .split('\n')
                .take(line)
                .map(|l| l.chars().count() + 1)
                .sum();
            Some(vix_org::footnote(before, start + col).0)
        }
        "new-heading" => Some(vix_org::new_heading(before, line).0),
        "paste-subtree" => {
            let clip = field(spec, "clip").unwrap_or_default().replace("\\n", "\n");
            vix_org::paste_subtree(before, line, &clip).map(|(t, _)| t)
        }
        "schedule" | "deadline" => {
            let keyword = if command == "schedule" {
                "SCHEDULED"
            } else {
                "DEADLINE"
            };
            vix_org::plan(
                before,
                line,
                keyword,
                field(spec, "stamp").unwrap_or_default(),
            )
        }
        "close" => vix_org::close_headline(before, line, NOW, ""),
        "sort-alpha" => vix_org::sort_children(before, line),
        "todo-done" | "todo-cycle" => vix_org::cycle_todo_at(before, line, NOW),
        "todo-next" | "todo-previous" => {
            vix_org::shift_todo_at(before, line, NOW, command == "todo-next")
        }
        "todo-next-set" | "todo-previous-set" => {
            vix_org::switch_todo_set_at(before, line, NOW, command == "todo-next-set")
        }
        "day-up" | "day-down" => {
            let col: usize = field(spec, "col").and_then(|c| c.parse().ok()).unwrap_or(0);
            let start: usize = before
                .split('\n')
                .take(line)
                .map(|l| l.chars().count() + 1)
                .sum();
            let delta = if command == "day-up" { 1 } else { -1 };
            vix_org::shift_timestamp_at(before, start + col, delta).map(|(t, _)| t)
        }
        "move-subtree-up" => vix_org::move_subtree_up(before, line).map(|(t, _)| t),
        "move-subtree-down" => vix_org::move_subtree_down(before, line).map(|(t, _)| t),
        "set-tags" => vix_org::set_tags(before, line, field(spec, "tags").unwrap_or_default()),
        "promote-subtree" => vix_org::promote(before, line),
        "demote-subtree" => vix_org::demote(before, line),
        "priority-up" => vix_org::priority_up(before, line, 'A', 'C', 'B'),
        "priority-down" => vix_org::priority_down(before, line, 'A', 'C', 'B'),
        "toggle-checkbox" => {
            vix_org::toggle_checkbox(before, line).map(|t| vix_org::update_statistics(&t))
        }
        other => panic!("no replay for command {other:?}"),
    }
}

/// What `vix_org::agenda_view` makes of `before` for an `agenda` case: its
/// `start:` day and `span:` (day, week, month or a number of days), today
/// being the recorder's fixed 2026-12-14.
fn replay_agenda(spec: &str, before: &str) -> Option<String> {
    let (y, m, d) = field(spec, "start").and_then(|s| {
        let mut p = s.split('-').map(|n| n.parse::<i64>().ok());
        Some((p.next()??, p.next()??, p.next()??))
    })?;
    let days = match field(spec, "span") {
        Some("day") => 1,
        Some("week") => 7,
        Some("month") => {
            let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            [
                31,
                if leap { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ][usize::try_from(m - 1).unwrap_or(0)]
        }
        other => other.and_then(|n| n.parse().ok()).unwrap_or(7),
    };
    let files = [("case.org".to_string(), before.to_string())];
    Some(vix_org::agenda_view(
        &files,
        (y, m, d),
        days,
        (2026, 12, 14),
        80,
        14,
    ))
}

/// The value of `key` in a `.cmd` file.
fn field<'a>(spec: &'a str, key: &str) -> Option<&'a str> {
    spec.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .map(str::trim)
}

#[test]
fn vix_does_what_org_does_on_every_golden_case() {
    let cases = cases();
    assert!(cases.len() >= 76, "found only {} cases", cases.len());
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
        let got = replay(command, &spec, &before, line.saturating_sub(1)).unwrap_or(before);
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
