//! Tags (`:tag1:tag2:`), the `:PROPERTIES:` drawer, archiving a subtree,
//! and date/timestamp handling (parsing, shifting the date under the
//! cursor, and `SCHEDULED:`/`DEADLINE:` planning lines). Extracted from
//! `lib.rs` (T516). `TAGS` and `is_planning` stay `pub(crate)`:
//! `columns.rs` needs both (to render a column-view table cell and to
//! skip a headline's planning line when placing a dblock), and
//! `text_refs::column_view` needs `TAGS` too. `line_of_char` stays
//! `pub(crate)` for `text_refs`'s Footnotes functions.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

use super::{drawer_range, governing, headline_level, relevel, subtree_range};
use crate::agenda::days_from_civil;
use crate::{add_or, line_at, next, sub_or};

// ----- Tags & properties -----------------------------------------------------

/// The trailing `:tag1:tag2:` group on a headline, with leading whitespace.
#[expect(
    clippy::expect_used,
    reason = "fixed regex literal, compiled once and covered by tests"
)]
pub(crate) static TAGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t]+(:(?:[A-Za-z0-9_@#%]+:)+)[ \t]*$").expect("tags regex"));

/// The tags of the headline governing `line`, colon-joined without the outer
/// colons (e.g. `"work:urgent"`, `""` when untagged). `None` off any subtree.
#[must_use]
pub fn get_tags(text: &str, line: usize) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = governing(&lines, line)?;
    Some(
        TAGS.captures(line_at(&lines, h))
            .map_or_else(String::new, |c| c[1].trim_matches(':').replace("::", ":")),
    )
}

/// Set the tags of the headline governing `line` (Org `C-c C-q`). `tags` may be
/// colon-, comma-, or space-separated; empty input removes all tags.
#[must_use]
pub fn set_tags(text: &str, line: usize, tags: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = governing(&lines, line)?;
    let head = TAGS.replace(line_at(&lines, h), "").trim_end().to_string();
    let list: Vec<&str> = tags
        .split([':', ',', ' ', '\t'])
        .filter(|s| !s.is_empty())
        .collect();
    let mut out: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    *out.get_mut(h)? = if list.is_empty() {
        head
    } else {
        align_tags(&head, &format!(":{}:", list.join(":")))
    };
    Some(out.join("\n"))
}

/// Org's default `org-tags-column`: tags end at this display column.
const TAGS_COLUMN: usize = 77;

/// `head` with `tags` placed as Org places them (checked against Org 9.8.7,
/// T1009): right-aligned to end at [`TAGS_COLUMN`], or one space after a
/// heading too long for that. Widths are display widths, as Emacs counts.
fn align_tags(head: &str, tags: &str) -> String {
    use unicode_width::UnicodeWidthStr;
    let pad = TAGS_COLUMN
        .saturating_sub(head.width())
        .saturating_sub(tags.width())
        .max(1);
    format!("{head}{}{tags}", " ".repeat(pad))
}

/// `headline` with its tags (if any) aligned again, as Org does whenever it
/// rewrites a headline: a TODO change, a priority change, promote and demote
/// (checked against Org 9.8.7, T1009).
pub(crate) fn realign_tags(headline: &str) -> String {
    match TAGS.captures(headline).and_then(|c| c.get(1)) {
        Some(tags) => align_tags(TAGS.replace(headline, "").trim_end(), tags.as_str()),
        None => headline.to_string(),
    }
}

/// `text` with the tags of the headline at `line` aligned again.
pub(crate) fn realign_at(text: &str, line: usize) -> String {
    text.split('\n')
        .enumerate()
        .map(|(i, l)| {
            if i == line {
                realign_tags(l)
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Add `tag` to the governing headline, or remove it when already present
/// (case-sensitive), like Org `C-c C-x a` for the ARCHIVE tag.
#[must_use]
pub fn toggle_tag(text: &str, line: usize, tag: &str) -> Option<String> {
    let cur = get_tags(text, line)?;
    let mut list: Vec<&str> = cur.split(':').filter(|s| !s.is_empty()).collect();
    if let Some(i) = list.iter().position(|t| *t == tag) {
        list.remove(i);
    } else {
        list.push(tag);
    }
    set_tags(text, line, &list.join(":"))
}

/// Whether `line` is an Org planning line (`SCHEDULED:` / `DEADLINE:` /
/// `CLOSED:` after the headline).
pub(crate) fn is_planning(line: &str) -> bool {
    let t = line.trim_start();
    ["SCHEDULED:", "DEADLINE:", "CLOSED:"]
        .iter()
        .any(|k| t.starts_with(k))
}

/// Set property `name` to `value` in the `:PROPERTIES:` drawer of the headline
/// governing `line` (Org `C-c C-x p`), creating the drawer (after any planning
/// line) when missing and replacing the property when present.
#[must_use]
pub fn set_property(text: &str, line: usize, name: &str, value: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = governing(&lines, line)?;
    let mut at = next(h);
    // Past the end `line_at` is "", which is neither planning nor a drawer.
    if is_planning(line_at(&lines, at)) {
        at = next(at);
    }
    let mut out: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    // As Org writes it (checked against Org 9.8.7): at the drawer's (or the
    // planning line's) indentation, the name padded to 10 (`%-10s %s`).
    // The planning line when there is one, else the drawer: both right under `h`.
    let near = line_at(&lines, next(h));
    let indent: String = near
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let entry = format!("{indent}{:<10} {value}", format!(":{name}:"));
    let needle = format!(":{}:", name.to_ascii_lowercase());
    if line_at(&lines, at)
        .trim()
        .eq_ignore_ascii_case(":PROPERTIES:")
    {
        let (_, end) = drawer_range(&lines, at)?;
        if let Some(i) = (next(at)..end).find(|&i| {
            line_at(&lines, i)
                .trim_start()
                .to_ascii_lowercase()
                .starts_with(&needle)
        }) {
            *out.get_mut(i)? = entry;
        } else {
            out.insert(end, entry);
        }
    } else {
        out.splice(
            at..at,
            [
                format!("{indent}:PROPERTIES:"),
                entry,
                format!("{indent}:END:"),
            ],
        );
    }
    Some(out.join("\n"))
}

// ----- Archive ---------------------------------------------------------------

/// Cut the subtree governing `line` for archiving: returns the remaining text
/// and the extracted subtree, promoted to level 1 with an `:ARCHIVE_TIME:`
/// property stamped `time` (Org `C-c C-x C-s`). `None` off any subtree.
#[must_use]
pub fn archive_subtree(text: &str, line: usize, time: &str) -> Option<(String, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = governing(&lines, line)?;
    let (ss, se) = subtree_range(&lines, h)?;
    let level = headline_level(line_at(&lines, ss))?;
    let delta = 1_i64.checked_sub(i64::try_from(level).ok()?)?;
    let block: Vec<String> = lines
        .get(ss..se)?
        .iter()
        .map(|l| relevel(l, delta))
        .collect();
    let block = set_property(&block.join("\n"), 0, "ARCHIVE_TIME", time)?;
    let rest: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !(ss..se).contains(i))
        .map(|(_, s)| *s)
        .collect();
    Some((rest.join("\n"), block))
}

#[path = "archive.rs"]
mod archive;
pub use archive::archive_subtree_in;

// ----- Dates & scheduling ----------------------------------------------------

/// Parse `YYYY-MM-DD` into `(year, month, day)`.
pub(crate) fn parse_ymd(s: &str) -> Option<(i64, i64, i64)> {
    let bytes = s.as_bytes();
    if s.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year: i64 = s.get(..4).unwrap_or_default().parse().ok()?;
    let month: i64 = s.get(5..7).unwrap_or_default().parse().ok()?;
    let day: i64 = s.get(8..10).unwrap_or_default().parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((year, month, day))
}

/// Civil date for days since 1970-01-01 (inverse of [`days_from_civil`]).
///
/// Delegates to `vix-civil-date` (Run H, T520) — this crate,
/// `vix-file-information-panel`, and `vix-git` used to each hand-roll an
/// independent copy of the same algorithm.
fn civil_from_days(z: i64) -> Option<(i64, i64, i64)> {
    vix_civil_date::civil_from_days(z)
}

/// Weekday abbreviation for a day count since 1970-01-01 (a Thursday, hence the
/// table starting at `Thu`); `rem_euclid` keeps pre-1970 dates correct.
pub(crate) fn weekday_name(days: i64) -> &'static str {
    match days.rem_euclid(7) {
        0 => "Thu",
        1 => "Fri",
        2 => "Sat",
        3 => "Sun",
        4 => "Mon",
        5 => "Tue",
        _ => "Wed",
    }
}

/// An Org timestamp for a `YYYY-MM-DD` date with the weekday computed:
/// `<2026-08-05 Wed>` (active) or `[2026-08-05 Wed]` (inactive). `None` on a
/// malformed date.
#[must_use]
pub fn timestamp_for(date: &str, active: bool) -> Option<String> {
    let (y, m, d) = parse_ymd(date)?;
    let dow = weekday_name(days_from_civil(y, m, d)?);
    Some(if active {
        format!("<{date} {dow}>")
    } else {
        format!("[{date} {dow}]")
    })
}

/// A `YYYY-MM-DD` date with an optional weekday, as found inside timestamps.
/// The weekday is one of the abbreviations Vix itself writes (`Mon`..`Sun`) and
/// a whole word: any other word after a date (`on`, `the`, `Wedding`) is prose,
/// not a weekday, and is left alone.
#[expect(
    clippy::expect_used,
    reason = "fixed regex literal, compiled once and covered by tests"
)]
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\d{4}-\d{2}-\d{2}( (?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)\b)?").expect("date regex")
});

/// The 0-based line index and starting char offset of the line containing char
/// offset `cursor`.
pub(crate) fn line_of_char(text: &str, cursor: usize) -> (usize, usize) {
    let mut start = 0;
    for (i, l) in text.split('\n').enumerate() {
        let len = l.chars().count();
        if cursor <= add_or(start, len, usize::MAX) {
            return (i, start);
        }
        start = add_or(start, next(len), usize::MAX);
    }
    (sub_or(text.split('\n').count(), 1, 0), start)
}

/// Shift the date under the cursor by `delta_days`, rewriting its weekday (Org
/// `S-↑`/`S-↓` on a timestamp). Falls back to the line's only date when the
/// cursor is not on one; `None` when the line has no date or several.
#[must_use]
pub fn shift_timestamp_at(text: &str, cursor: usize, delta_days: i64) -> Option<(String, usize)> {
    let (line_idx, line_start) = line_of_char(text, cursor);
    let lines: Vec<&str> = text.split('\n').collect();
    let l = *lines.get(line_idx)?;
    let col = sub_or(cursor, line_start.min(cursor), 0);
    let matches: Vec<regex::Match> = DATE.find_iter(l).collect();
    let m = matches
        .iter()
        .find(|m| {
            let sc = l.get(..m.start()).unwrap_or_default().chars().count();
            let ec = add_or(
                sc,
                l.get(m.start()..m.end())
                    .unwrap_or_default()
                    .chars()
                    .count(),
                usize::MAX,
            );
            (sc..=ec).contains(&col)
        })
        .or(match matches.as_slice() {
            [only] => Some(only),
            _ => None,
        })?;
    let (y, mo, d) = parse_ymd(m.as_str().get(..10)?)?;
    let days = days_from_civil(y, mo, d)?.checked_add(delta_days)?;
    let (ny, nm, nd) = civil_from_days(days)?;
    let mut new_date = format!("{ny:04}-{nm:02}-{nd:02}");
    if m.as_str().len() > 10 {
        let _ = write!(new_date, " {}", weekday_name(days));
    }
    let new_line = format!(
        "{}{}{}",
        l.get(..m.start()).unwrap_or_default(),
        new_date,
        l.get(m.end()..).unwrap_or_default()
    );
    let mut out: Vec<&str> = lines.clone();
    *out.get_mut(line_idx)? = &new_line;
    Some((out.join("\n"), cursor))
}

/// Set the `SCHEDULED:`/`DEADLINE:` (`keyword`) entry of the headline governing
/// `line` to `stamp` (a full `<…>` timestamp): replace it on an existing
/// planning line, put it at the front of that line (where Org 9.8.7 puts it,
/// T1009), or insert a new planning line after the headline (Org `C-c C-s` /
/// `C-c C-d`).
#[must_use]
pub fn plan(text: &str, line: usize, keyword: &str, stamp: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = governing(&lines, line)?;
    let pl = next(h);
    let planning = line_at(&lines, pl);
    let mut out: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    if is_planning(planning) {
        let re = Regex::new(&format!(r"{keyword}:\s*[<\[][^>\]]*[>\]]")).ok()?;
        *out.get_mut(pl)? = if re.is_match(planning) {
            re.replace(planning, format!("{keyword}: {stamp}").as_str())
                .into_owned()
        } else {
            let rest = planning.trim_start();
            let indent: String = planning.chars().take_while(|c| c.is_whitespace()).collect();
            format!("{indent}{keyword}: {stamp} {}", rest.trim_end())
        };
    } else {
        out.insert(pl, format!("{keyword}: {stamp}"));
    }
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only `YYYY-MM-DD` with a real month and day parses; a line's only
    /// timestamp shifts even when the cursor is not on it.
    #[test]
    fn dates_parse_strictly_and_a_lone_stamp_shifts() {
        assert_eq!(parse_ymd("2026-12-14"), Some((2026, 12, 14)));
        for bad in [
            "2026/12-14",
            "2026-12/14",
            "2026-12-1",
            "2026-13-01",
            "2026-00-10",
            "2026-12-32",
            "2026-12-00",
        ] {
            assert_eq!(parse_ymd(bad), None, "{bad}");
        }
        let text = "SCHEDULED: <2026-12-14 Mon>";
        let (out, _) = shift_timestamp_at(text, 0, 1).unwrap();
        assert_eq!(out, "SCHEDULED: <2026-12-15 Tue>");
        assert_eq!(
            shift_timestamp_at("<2026-12-14 Mon> <2026-12-20 Sun>", 17, 1),
            None,
            "two stamps, cursor on neither"
        );
    }

    /// T1009: tags end at column 77, as Org places them, counting display
    /// width; a heading too long for that keeps one space before them.
    #[test]
    fn tags_are_aligned_as_org_aligns_them() {
        assert_eq!(
            align_tags("* Task", ":a:"),
            format!("* Task{}:a:", " ".repeat(68))
        );
        assert_eq!(
            align_tags("* 日本", ":a:"),
            format!("* 日本{}:a:", " ".repeat(68))
        );
        let long = format!("* {}", "w".repeat(80));
        assert_eq!(set_tags(&long, 0, "t"), Some(format!("{long} :t:")));
    }
}
