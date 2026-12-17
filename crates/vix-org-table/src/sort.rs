//! Sorting a table's rows (`org-table-sort-lines`), split from `lib.rs`.

use super::{Row, is_table_line, parse, render_at, splice_lines, table_range};

/// How [`sort_rows`] should compare each row's key cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKind {
    /// Compare cell text as strings.
    Alphabetic,
    /// Parse cells as numbers; unparsable cells sort last.
    Numeric,
    /// Parse cells as an Org/ISO-ish timestamp or `HH:MM`, sorting
    /// chronologically; falls back to alphabetic comparison on parse failure.
    Time,
}

/// Sort the data rows in `[first_line, last_line]` (inclusive) by their
/// 0-indexed `column`, in place. Hlines within the range keep their line
/// position and no row crosses one: each run of data rows between hlines (a
/// header, a body, ...) is sorted on its own, its contents reordered into its
/// own slots. Sorting a whole table with a header rule therefore leaves the
/// header where it is; [`section_range`](crate::section_range) gives the one section a cursor is in.
#[must_use]
pub fn sort_rows(
    text: &str,
    first_line: usize,
    last_line: usize,
    column: usize,
    kind: SortKind,
    reverse: bool,
    case_sensitive: bool,
) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    // (`split` always yields a line, so there is no empty case.)
    if first_line > last_line || last_line >= lines.len() {
        return None;
    }
    if !lines[first_line..=last_line]
        .iter()
        .any(|l| is_table_line(l))
    {
        return None;
    }
    // The whole table is parsed and rendered again, so the sorted rows keep
    // the widths and alignment the rest of the table gives them, as Org
    // keeps them (T1009); only rows in the range move.
    let anchor = (first_line..=last_line).find(|&i| is_table_line(lines[i]))?;
    let (tf, tl) = table_range(text, anchor)?;
    let mut table = parse(text, tf, tl);
    // Rows never cross a horizontal rule: each run of data rows between rules
    // (a header, a body, ...) is sorted on its own, into its own slots.
    let mut runs: Vec<(Vec<usize>, Vec<Vec<String>>)> = Vec::new();
    let mut open = false;
    for (i, row) in table.rows.iter().enumerate() {
        if !(first_line..=last_line).contains(&(tf + i)) {
            open = false;
            continue;
        }
        if let Row::Data(cells) = row {
            match runs.last_mut() {
                Some((slots, rows)) if open => {
                    slots.push(i);
                    rows.push(cells.clone());
                }
                _ => runs.push((vec![i], vec![cells.clone()])),
            }
            open = true;
        } else {
            open = false;
        }
    }
    if runs.is_empty() {
        return None;
    }
    for (slots, mut rows) in runs {
        sort_rows_by_key(&mut rows, column, kind, case_sensitive);
        if reverse {
            rows.reverse();
        }
        for (slot, cells) in slots.into_iter().zip(rows) {
            table.rows[slot] = Row::Data(cells);
        }
    }
    let rendered = render_at(text, tf, &table);
    Some(splice_lines(text, tf, tl, &rendered))
}

/// Sort `rows` in place by their `column`-th cell, per `kind`.
fn sort_rows_by_key(rows: &mut [Vec<String>], column: usize, kind: SortKind, case_sensitive: bool) {
    match kind {
        SortKind::Alphabetic => rows.sort_by(|a, b| {
            text_key(a.get(column), case_sensitive).cmp(&text_key(b.get(column), case_sensitive))
        }),
        SortKind::Numeric => rows.sort_by(|a, b| {
            let na = a
                .get(column)
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(f64::INFINITY);
            let nb = b
                .get(column)
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(f64::INFINITY);
            na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal)
        }),
        SortKind::Time => rows.sort_by(|a, b| {
            let ka = a.get(column).map_or_default(String::as_str);
            let kb = b.get(column).map_or_default(String::as_str);
            match (parse_time_key(ka), parse_time_key(kb)) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => text_key(a.get(column), case_sensitive)
                    .cmp(&text_key(b.get(column), case_sensitive)),
            }
        }),
    }
}

/// A comparison key for `Alphabetic`/fallback text sorting.
fn text_key(cell: Option<&String>, case_sensitive: bool) -> String {
    let raw = cell.map_or_default(String::as_str);
    if case_sensitive {
        raw.to_string()
    } else {
        raw.to_lowercase()
    }
}

/// Whether `s` is exactly `n` ASCII digits.
pub(crate) fn is_ascii_digits(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit())
}

/// Permissively parse `raw` as an Org/ISO-ish timestamp (`<YYYY-MM-DD [Www]
/// [HH:MM]>`, with or without the brackets) or a bare `H:MM`/`HH:MM` duration,
/// into a string key that sorts chronologically. Bare durations (no date) sort
/// after every dated timestamp, under a sentinel date. `None` if `raw` matches
/// neither shape.
pub(crate) fn parse_time_key(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches(['<', '>', '[', ']']);

    if let Some((h, m)) = s.split_once(':')
        && s.matches(':').count() == 1
        && !h.is_empty()
        && h.len() <= 2
        && h.bytes().all(|b| b.is_ascii_digit())
        && is_ascii_digits(m, 2)
        && let Ok(hh) = h.parse::<u32>()
        && hh < 24
    {
        return Some(format!("9999-99-99 {h:0>2}:{m}"));
    }

    // `get` rather than indexing: `s` is user text, and a multi-byte char
    // straddling byte 4, 7 or 10 would make a slice panic.
    if let Some(date) = s.get(0..10).filter(|d| {
        d.is_ascii()
            && d.get(0..4).is_some_and(|y| is_ascii_digits(y, 4))
            && d.as_bytes()[4] == b'-'
            && d.get(5..7).is_some_and(|mo| is_ascii_digits(mo, 2))
            && d.as_bytes()[7] == b'-'
            && d.get(8..10).is_some_and(|dd| is_ascii_digits(dd, 2))
    }) {
        // `date` is 10 ASCII bytes, so byte 10 is a char boundary.
        let rest = s.get(10..).unwrap_or_default().trim_start();
        let rest = rest.split_once(' ').map_or(rest, |(first, tail)| {
            if !first.is_empty() && first.chars().all(char::is_alphabetic) {
                tail.trim_start()
            } else {
                rest
            }
        });
        let time = rest
            .split_once(':')
            .filter(|(h, _)| !h.is_empty() && h.len() <= 2 && h.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|(h, m)| {
                let mm = m.get(..2).filter(|mm| is_ascii_digits(mm, 2))?;
                Some(format!("{h:0>2}:{mm}"))
            })
            .unwrap_or_else(|| "00:00".to_string());
        return Some(format!("{date} {time}"));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Durations and dates become chronological keys; anything not quite
    /// one is not a key, and a malformed time after a date reads as 00:00.
    #[test]
    fn time_keys() {
        assert_eq!(parse_time_key("9:30").as_deref(), Some("9999-99-99 09:30"));
        for not in ["24:00", "123:00", "a:00", ":00", "9:3", "1:2:3"] {
            assert_eq!(parse_time_key(not), None, "{not}");
        }
        assert_eq!(
            parse_time_key("<2026-12-14 Mon 9:05>").as_deref(),
            Some("2026-12-14 09:05")
        );
        assert_eq!(
            parse_time_key("2026-12-14").as_deref(),
            Some("2026-12-14 00:00")
        );
        for date in [
            "2026x12-14",
            "20a6-12-14",
            "2026-1a-14",
            "2026-12x14",
            "2026-12-1a",
            "2026-1-14",
        ] {
            assert_eq!(parse_time_key(date), None, "{date}");
        }
        for odd in ["2026-12-14 :05", "2026-12-14 123:05", "2026-12-14 a1:05"] {
            assert_eq!(
                parse_time_key(odd).as_deref(),
                Some("2026-12-14 00:00"),
                "{odd}"
            );
        }
        assert!(
            is_ascii_digits("123", 3) && !is_ascii_digits("12a", 3) && !is_ascii_digits("12", 3)
        );
    }

    /// A range whose first line is after its last is refused; a one-line
    /// range on a table row is a sort of that row.
    #[test]
    fn sort_ranges() {
        let text = "| b |\n| a |";
        assert_eq!(
            sort_rows(text, 1, 0, 0, SortKind::Alphabetic, false, false),
            None
        );
        assert_eq!(
            sort_rows(text, 0, 5, 0, SortKind::Alphabetic, false, false),
            None
        );
        assert!(sort_rows(text, 0, 0, 0, SortKind::Alphabetic, false, false).is_some());
        assert_eq!(
            sort_rows(text, 0, 1, 0, SortKind::Alphabetic, false, false).as_deref(),
            Some("| a |\n| b |")
        );
    }
}
