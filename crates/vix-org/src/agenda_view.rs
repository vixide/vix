//! The agenda as Org 9.8.7 lays it out (T1012): `org-agenda-list` for a span
//! of days, checked against Emacs golden cases under `agenda/` (no time
//! grid, starting on the given day). Deadlines warn on today within 14 days
//! (or their own `-Nd`) and show on their own day; a past scheduled item
//! stays on today as `Sched. Nx:` until done; repeaters show every
//! occurrence in the span; ranges show `(k/n):` on each day; a day's items
//! are timed first by time, then by Org's urgency.

use crate::todo_meta::keywords::{is_done, keyword_of, sets_of_lines};
use std::fmt::Write as _;

use crate::{headline_level, next};

/// `a + b`, saturating (day numbers and urgencies stay far from the bounds).
fn add(a: i64, b: i64) -> i64 {
    a.saturating_add(b)
}

/// `a - b`, saturating.
fn sub(a: i64, b: i64) -> i64 {
    a.saturating_sub(b)
}

/// `a / b`, rounding down; 0 for a zero divisor.
fn div(a: i64, b: i64) -> i64 {
    a.checked_div_euclid(b).unwrap_or(0)
}

/// `a mod b`, never negative; 0 for a zero divisor.
fn rem(a: i64, b: i64) -> i64 {
    a.checked_rem_euclid(b).unwrap_or(0)
}

/// A day's line: its time of day (start, end), leader and urgency.
type DayLine = (Option<(Option<i64>, Option<i64>)>, String, i64);

/// A parsed active timestamp: its day number, start and end minutes, and
/// repeater and warning cookies.
#[derive(Debug, Clone, Copy)]
struct Stamp {
    day: i64,
    start: Option<i64>,
    end: Option<i64>,
    /// The repeater as a step in days (`+1w` is 7) or months (`+1m`), if any.
    repeat: Option<(i64, bool)>,
    /// A `-Nd` warning cookie, in days.
    warn: Option<i64>,
}

/// Parse the timestamp body `2026-12-14 Mon 10:00-11:00 +1w -3d`.
fn parse_stamp(body: &str) -> Option<Stamp> {
    let (y, m, d) = crate::properties_and_dates::parse_ymd(body.get(..10)?)?;
    let day = vix_civil_date::days_from_civil(y, m, d)?;
    let mut stamp = Stamp {
        day,
        start: None,
        end: None,
        repeat: None,
        warn: None,
    };
    for word in body.get(10..)?.split_whitespace() {
        if let Some((a, b)) = word.split_once('-').filter(|(a, _)| a.contains(':')) {
            stamp.start = minutes(a);
            stamp.end = minutes(b);
        } else if word.contains(':') {
            stamp.start = minutes(word);
        } else if let Some(rest) = word.strip_prefix(['+', '.']) {
            let rest = rest.trim_start_matches(['+', '.']);
            let n: i64 = rest.get(..rest.len().saturating_sub(1))?.parse().ok()?;
            stamp.repeat = match rest.chars().last()? {
                'd' => Some((n, false)),
                'w' => Some((n.checked_mul(7)?, false)),
                'm' => Some((n, true)),
                'y' => Some((n.checked_mul(12)?, true)),
                _ => None,
            };
        } else if let Some(rest) = word.strip_prefix('-') {
            let rest = rest.trim_start_matches('-');
            let n: i64 = rest.get(..rest.len().saturating_sub(1))?.parse().ok()?;
            stamp.warn = match rest.chars().last()? {
                'd' => Some(n),
                'w' => n.checked_mul(7),
                _ => None,
            };
        }
    }
    Some(stamp)
}

/// Minutes since midnight of `H:MM`.
fn minutes(hm: &str) -> Option<i64> {
    let (h, m) = hm.split_once(':')?;
    h.parse::<i64>()
        .ok()?
        .checked_mul(60)?
        .checked_add(m.parse().ok()?)
}

/// Whether `stamp` (with its repeater) falls on `day`.
fn occurs_on(stamp: &Stamp, day: i64) -> bool {
    if day <= stamp.day {
        return day == stamp.day; // a repeater never reaches back before its date
    }
    match stamp.repeat {
        Some((n, false)) if n > 0 => rem(sub(day, stamp.day), n) == 0,
        Some((n, true)) if n > 0 => {
            let (Some((y0, m0, d0)), Some((y, m, d))) = (
                vix_civil_date::civil_from_days(stamp.day),
                vix_civil_date::civil_from_days(day),
            ) else {
                return false;
            };
            let months = add(sub(y, y0).saturating_mul(12), sub(m, m0));
            d == d0 && rem(months, n) == 0 // a later day on the same date is a later month
        }
        _ => false,
    }
}

/// The first day on or after `from` that `stamp` falls on, within a year.
fn next_occurrence(stamp: &Stamp, from: i64) -> Option<i64> {
    if stamp.day >= from {
        return Some(stamp.day);
    }
    stamp.repeat?;
    (from..add(from, 400)).find(|&d| occurs_on(stamp, d))
}

/// One headline's agenda data.
struct Entry {
    /// Index of its file in the agenda's file list, and its headline line.
    at: (usize, usize),
    category: String,
    text: String,
    tags: String,
    done: bool,
    priority: i64,
    deadline: Option<Stamp>,
    scheduled: Option<Stamp>,
    plain: Vec<(Stamp, Option<Stamp>)>,
}

/// One line of a day: its sort keys and text.
struct Line {
    at: (usize, usize),
    time: Option<i64>,
    urgency: i64,
    text: String,
}

/// The active timestamps (`<…>`, and `<…>--<…>` ranges) in `line`.
fn active_stamps(line: &str) -> Vec<(Stamp, Option<Stamp>)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('<') {
        let after = rest.get(next(open)..).unwrap_or_default();
        let Some(close) = after.find('>') else { break };
        let Some(first) = after.get(..close).and_then(parse_stamp) else {
            rest = after;
            continue;
        };
        rest = after.get(next(close)..).unwrap_or_default();
        let second = rest.strip_prefix("--<").and_then(|r| {
            let c = r.find('>')?;
            let s = parse_stamp(r.get(..c)?)?;
            Some((s, r.get(next(c)..).unwrap_or_default()))
        });
        match second {
            Some((s, r)) => {
                out.push((first, Some(s)));
                rest = r;
            }
            None => out.push((first, None)),
        }
    }
    out
}

/// The agenda data of every headline of `text` (file name `file`).
fn entries(index: usize, file: &str, text: &str) -> Vec<Entry> {
    let lines: Vec<&str> = text.split('\n').collect();
    let sets = sets_of_lines(&lines);
    let mut out = Vec::new();
    // The file's own category, worked out once (T1018), and each headline's
    // inherited one in one pass down the file.
    let mut file_category: Option<String> = None;
    let inherited = crate::columns::inherited_categories(&lines);
    for (h, head) in lines.iter().enumerate() {
        let Some(level) = headline_level(head) else {
            continue;
        };
        let end = lines
            .iter()
            .skip(next(h))
            .position(|l| headline_level(l).is_some())
            .map_or(lines.len(), |p| next(h).saturating_add(p));
        let tags_re = &crate::properties_and_dates::TAGS;
        let tags = tags_re
            .captures(head)
            .and_then(|c| c.get(1))
            .map_or("", |m| m.as_str());
        let bare = tags_re.replace(head, "");
        // Org shows the title without its own timestamps (their time goes in
        // the time field).
        let text = without_stamps(bare.get(next(level)..).unwrap_or_default());
        let keyword = keyword_of(&sets, head);
        let cookie = text
            .strip_prefix(keyword.unwrap_or_default())
            .unwrap_or(&text)
            .trim_start()
            .strip_prefix("[#")
            .and_then(|r| r.chars().next());
        let priority = match cookie {
            Some('A') => 2000,
            Some('C') => 0,
            _ => 1000,
        };
        let mut entry = Entry {
            at: (index, h),
            category: inherited.get(&h).cloned().flatten().unwrap_or_else(|| {
                file_category
                    .get_or_insert_with(|| crate::columns::file_category(&lines, Some(file)))
                    .clone()
            }),
            text,
            tags: tags.to_string(),
            done: keyword.is_some_and(|k| is_done(&sets, k)),
            priority,
            deadline: None,
            scheduled: None,
            plain: Vec::new(),
        };
        for (i, line) in lines.iter().enumerate().take(end).skip(h) {
            let planning = i == next(h) && crate::properties_and_dates::is_planning(line);
            if planning {
                for (key, slot) in [
                    ("DEADLINE:", &mut entry.deadline),
                    ("SCHEDULED:", &mut entry.scheduled),
                ] {
                    if let Some(at) = line.find(key) {
                        let after = line.get(at..).unwrap_or_default();
                        *slot = active_stamps(after).first().map(|(s, _)| *s);
                    }
                }
            } else {
                entry.plain.extend(active_stamps(line));
            }
        }
        out.push(entry);
    }
    out
}

/// `title` with its active timestamps (`<…>`) taken out and the spaces
/// around them closed up.
fn without_stamps(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(open) = rest.find('<') {
        let after = rest.get(next(open)..).unwrap_or_default();
        let close = after
            .find('>')
            .filter(|&c| after.get(..c).and_then(parse_stamp).is_some());
        if let Some(close) = close {
            out.push_str(rest.get(..open).unwrap_or_default());
            rest = after.get(next(close)..).unwrap_or_default();
        } else {
            out.push_str(rest.get(..next(open)).unwrap_or_default());
            rest = after;
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The time field: ` 9:15-9:30`, `12:30......`, padded to 12.
fn time_field(start: Option<i64>, end: Option<i64>) -> String {
    let Some(s) = start else { return String::new() };
    let hm = |m: i64| format!("{}:{:02}", div(m, 60), rem(m, 60));
    let field = match end {
        Some(e) => format!("{:>5}-{}", hm(s), hm(e)),
        None => format!("{:>5}......", hm(s)),
    };
    format!("{field:<12}")
}

/// The lines `entry` gives day `day` when today is `today`.
fn lines_for(entry: &Entry, day: i64, today: i64, warn_days: i64) -> Vec<DayLine> {
    let mut out = Vec::new();
    if let Some(dl) = entry.deadline {
        if day == today {
            // Done or overdue: its own date; else the next time it falls due.
            let occ = if entry.done {
                Some(dl.day)
            } else {
                next_occurrence(&dl, today.min(dl.day))
            };
            if let Some(occ) = occ {
                let diff = sub(occ, today);
                let warn = dl.warn.unwrap_or(warn_days);
                let leader = match diff.cmp(&0) {
                    std::cmp::Ordering::Equal => Some("Deadline:  ".to_string()),
                    _ if entry.done => None,
                    std::cmp::Ordering::Less => {
                        Some(format!("{:2} d. ago: ", diff.saturating_neg()))
                    }
                    std::cmp::Ordering::Greater if diff <= warn => {
                        Some(format!("In {diff:3} d.: "))
                    }
                    std::cmp::Ordering::Greater => None,
                };
                if let Some(l) = leader {
                    out.push((
                        // A warning or an overdue line has no time of day.
                        dl.start.filter(|_| diff == 0).map(|s| (Some(s), dl.end)),
                        l,
                        sub(entry.priority, diff),
                    ));
                }
            }
        } else if occurs_on(&dl, day) {
            out.push((
                dl.start.map(|s| (Some(s), dl.end)),
                "Deadline:  ".to_string(),
                entry.priority,
            ));
        }
    }
    if let Some(sc) = entry.scheduled {
        let time = sc.start.map(|s| (Some(s), sc.end));
        if day == today && sc.day < today {
            if !entry.done {
                let diff = sub(today, sc.day);
                out.push((
                    time,
                    format!("Sched.{diff:2}x: "),
                    add(add(99, diff), entry.priority),
                ));
            }
        } else if occurs_on(&sc, day) {
            out.push((time, "Scheduled: ".to_string(), add(99, entry.priority)));
        }
    }
    for (first, second) in &entry.plain {
        match second {
            Some(last) if day >= first.day && day <= last.day => {
                let n = add(sub(last.day, first.day), 1);
                let k = add(sub(day, first.day), 1);
                out.push((None, format!("({k}/{n}): "), entry.priority));
            }
            None if occurs_on(first, day) => {
                out.push((
                    first.start.map(|s| (Some(s), first.end)),
                    String::new(),
                    entry.priority,
                ));
            }
            _ => {}
        }
    }
    out
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Whether `days` days from `first` are a whole month, from its 1st (Org's
/// month view; a 31-day numeric span from the 1st reads the same).
fn is_month(first: i64, days: usize) -> bool {
    let Some((y, m, d)) = vix_civil_date::civil_from_days(first) else {
        return false;
    };
    let next = if m == 12 {
        (add(y, 1), 1)
    } else {
        (y, add(m, 1))
    };
    let end = vix_civil_date::days_from_civil(next.0, next.1, 1).unwrap_or(first);
    d == 1 && usize::try_from(sub(end, first)).is_ok_and(|n| n == days)
}

/// Monday 0 … Sunday 6.
fn weekday(day: i64) -> usize {
    usize::try_from(rem(add(day, 3), 7)).unwrap_or(0)
}

/// The ISO week number of `day`.
fn iso_week(day: i64) -> i64 {
    let thursday = add(sub(day, i64::try_from(weekday(day)).unwrap_or(0)), 3);
    let (y, _, _) = vix_civil_date::civil_from_days(thursday).unwrap_or((1970, 1, 1));
    let jan1 = vix_civil_date::days_from_civil(y, 1, 1).unwrap_or(thursday);
    add(div(sub(thursday, jan1), 7), 1)
}

/// The agenda of `files` (`(name, text)`) for `days` days from `start`
/// (`(year, month, day)`), today being `today`, as `org-agenda-list` writes
/// it with no time grid, starting on `start`; tags end at column `width - 1`, and a
/// deadline without its own `-Nd` warns `warn_days` days ahead (Org's default is 14).
#[must_use]
pub fn agenda_view(
    files: &[(String, String)],
    start: (i64, i64, i64),
    days: usize,
    today: (i64, i64, i64),
    width: usize,
    warn_days: i64,
) -> String {
    agenda_view_mapped(files, start, days, today, width, warn_days).0
}

/// The sorted lines of day `day` for every entry of `all`.
fn day_lines(all: &[Entry], day: i64, today: i64, width: usize, warn_days: i64) -> Vec<Line> {
    // Deadlines, then scheduled, then plain timestamps, each in file
    // order (Org's org-agenda-entry-types), sorted stably by time and
    // urgency.
    let mut lines: Vec<Line> = Vec::new();
    for pass in 0..3 {
        for entry in all {
            for (time, leader, urgency) in lines_for(entry, day, today, warn_days) {
                let is_kind = match pass {
                    0 => {
                        leader.starts_with("Deadline")
                            || leader.contains("d. ago")
                            || leader.starts_with("In ")
                    }
                    1 => leader.starts_with("Sched"),
                    _ => {
                        !(leader.starts_with("Deadline")
                            || leader.contains("d. ago")
                            || leader.starts_with("In ")
                            || leader.starts_with("Sched"))
                    }
                };
                if !is_kind {
                    continue;
                }
                let (start_min, end_min) = time.unwrap_or((None, None));
                let mut text = format!(
                    "  {:<12}{}",
                    format!("{}:", entry.category),
                    time_field(start_min, end_min)
                );
                if !leader.is_empty() {
                    text.push_str(&leader);
                    text.push(' ');
                }
                text.push_str(&entry.text);
                if !entry.tags.is_empty() {
                    let used = text
                        .chars()
                        .count()
                        .saturating_add(entry.tags.chars().count());
                    let pad = width.saturating_sub(1).saturating_sub(used).max(1);
                    text.push_str(&" ".repeat(pad));
                    text.push_str(&entry.tags);
                }
                lines.push(Line {
                    at: entry.at,
                    time: start_min,
                    urgency,
                    text,
                });
            }
        }
    }
    lines.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => x.cmp(&y).then(b.urgency.cmp(&a.urgency)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.urgency.cmp(&a.urgency),
    });
    lines
}

/// [`agenda_view`] with, for each line of the text, the entry it shows as
/// `(index into files, 0-based headline line)`, or `None` for a header or
/// day line, so a host can act on the line under the cursor.
#[must_use]
pub fn agenda_view_mapped(
    files: &[(String, String)],
    start: (i64, i64, i64),
    days: usize,
    today: (i64, i64, i64),
    width: usize,
    warn_days: i64,
) -> (String, Vec<Option<(usize, usize)>>) {
    let mut map: Vec<Option<(usize, usize)>> = Vec::new();
    let Some(first) = vix_civil_date::days_from_civil(start.0, start.1, start.2) else {
        return (String::new(), map);
    };
    let today = vix_civil_date::days_from_civil(today.0, today.1, today.2).unwrap_or(first);
    let all: Vec<Entry> = files
        .iter()
        .enumerate()
        .flat_map(|(i, (name, text))| entries(i, name, text))
        .collect();
    let kind = match days {
        1 => "Day-agenda".to_string(),
        7 => "Week-agenda".to_string(),
        n if is_month(first, n) => "Month-agenda".to_string(),
        n => format!("{n} days-agenda"),
    };
    // The weeks the span covers: one, or the first and last.
    let last = add(first, i64::try_from(days.saturating_sub(1)).unwrap_or(0));
    let weeks = if iso_week(first) == iso_week(last) {
        format!("W{:02}", iso_week(first))
    } else {
        format!("W{:02}-W{:02}", iso_week(first), iso_week(last))
    };
    let mut out = format!("{kind} ({weeks}):\n");
    map.push(None);
    for offset in 0..days {
        let day = add(first, i64::try_from(offset).unwrap_or(0));
        let Some((y, m, d)) = vix_civil_date::civil_from_days(day) else {
            continue;
        };
        let week = if weekday(day) == 0 {
            format!(" W{:02}", iso_week(day))
        } else {
            String::new()
        };
        let month = MONTHS
            .get(usize::try_from(sub(m, 1)).unwrap_or(0))
            .copied()
            .unwrap_or_default();
        let name = WEEKDAYS.get(weekday(day)).copied().unwrap_or_default();
        let _ = writeln!(out, "{name:<10} {d:>2} {month} {y:>4}{week}");
        map.push(None);
        let lines = day_lines(&all, day, today, width, warn_days);
        for line in lines {
            out.push_str(&line.text);
            out.push('\n');
            map.push(Some(line.at));
        }
    }
    (out, map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i64, m: i64, d: i64) -> i64 {
        vix_civil_date::days_from_civil(y, m, d).unwrap()
    }

    /// Repeaters by day, week, month and year fall on their dates and never
    /// before the first; `+0d` does not repeat; a week cookie warns 7 days.
    #[test]
    fn stamps_repeat_and_warn_by_their_units() {
        let stamp = |s: &str| parse_stamp(s).unwrap();
        let weekly = stamp("2026-12-14 Mon +2w");
        assert!(occurs_on(&weekly, day(2026, 12, 28)) && !occurs_on(&weekly, day(2026, 12, 21)));
        let yearly = stamp("2026-12-14 Mon +1y");
        assert!(occurs_on(&yearly, day(2027, 12, 14)) && !occurs_on(&yearly, day(2027, 1, 14)));
        let daily = stamp("2026-12-14 Mon +1d");
        assert!(
            !occurs_on(&daily, day(2026, 12, 13)),
            "not before its first date"
        );
        let never = stamp("2026-12-14 Mon +0d");
        assert!(!occurs_on(&never, day(2026, 12, 15)));
        assert!(!occurs_on(&stamp("2026-12-14 Mon +0m"), day(2027, 1, 14)));
        assert_eq!(stamp("2026-12-14 Mon -1w").warn, Some(7));
        assert!(is_month(day(2026, 12, 1), 31));
        assert!(!is_month(day(2026, 12, 1), 7), "a week from the 1st");
        assert!(
            !is_month(day(2026, 12, 2), 31),
            "a month's length not from the 1st"
        );
    }

    #[test]
    fn the_map_ties_each_entry_line_to_its_headline() {
        let files = [(
            "a.org".to_string(),
            "* x\n* TODO Due\nDEADLINE: <2026-12-14 Mon>\n".to_string(),
        )];
        let (text, map) = agenda_view_mapped(&files, (2026, 12, 14), 1, (2026, 12, 14), 80, 14);
        assert_eq!(text.lines().count(), map.len());
        assert_eq!(map, vec![None, None, Some((0, 1))]);
    }

    /// `org_deadline_warning_days`: how far ahead a deadline without its own
    /// `-Nd` warns on today.
    #[test]
    fn the_warning_days_reach_as_far_as_asked() {
        let files = [(
            "a.org".to_string(),
            "* TODO Far\nDEADLINE: <2027-01-03 Sun>\n".to_string(),
        )];
        let warned = |days| agenda_view(&files, (2026, 12, 14), 1, (2026, 12, 14), 80, days);
        assert!(!warned(14).contains("Far"), "20 days out is past Org's 14");
        assert!(
            warned(30).contains("In  20 d.:  TODO Far"),
            "{}",
            warned(30)
        );
    }

    #[test]
    fn iso_weeks_and_weekdays() {
        assert_eq!(
            (weekday(day(2026, 12, 14)), iso_week(day(2026, 12, 14))),
            (0, 51)
        );
        assert_eq!(
            iso_week(day(2027, 1, 1)),
            53,
            "2027-01-01 is in 2026's week 53"
        );
        assert_eq!(iso_week(day(2026, 1, 1)), 1);
        assert_eq!(weekday(day(2026, 12, 20)), 6);
    }

    #[test]
    fn stamps_times_and_cookies() {
        let s = parse_stamp("2026-12-14 Mon 09:15-10:00 +1w -3d").unwrap();
        assert_eq!(
            (s.start, s.end, s.repeat, s.warn),
            (Some(555), Some(600), Some((7, false)), Some(3))
        );
        let m = parse_stamp("2026-11-17 Tue ++1m").unwrap();
        assert_eq!(m.repeat, Some((1, true)));
        assert!(occurs_on(&m, day(2026, 12, 17)) && !occurs_on(&m, day(2026, 12, 16)));
        assert_eq!(time_field(Some(555), Some(570)), " 9:15-9:30  ");
        assert_eq!(time_field(Some(750), None), "12:30...... ");
        assert_eq!(
            without_stamps("Call <2026-12-15 Tue 14:00> about it"),
            "Call about it"
        );
        assert_eq!(without_stamps("a <not a stamp> b"), "a <not a stamp> b");
    }
}
