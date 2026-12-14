//! Repeating tasks (T1011): marking a task with a `+`, `++` or `.+`
//! repeater done moves it on to its next date, as Org does.

use std::sync::LazyLock;

use regex::Regex;

use super::{DONE, TODO, headline_level, next, owned_at, set_headline_keyword, split_keyword};

/// An active timestamp with a repeater: date, optional weekday, optional time
/// or time range, the repeater (`+`, `++` or `.+`, a count and a unit),
/// and an optional warning or delay cookie, which is kept as it is.
/// `None` only if the literal fails to compile, which its tests rule out;
/// then no timestamp repeats.
static REPEATING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"<(\d{4}-\d{2}-\d{2})(?: [A-Za-z]{2,3})?((?: \d{1,2}:\d{2}(?:-\d{1,2}:\d{2})?)?) (\+\+|\.\+|\+)(\d+)([dwmy])((?: -{1,2}\d+[hdwmy])?)>",
    )
    .ok()
});

/// Day count since 1970-01-01 for `(year, month, day)` where `day` may run
/// past the month's end: the extra days roll into the next month, as Emacs's
/// date arithmetic does (Jan 31 plus one month is Mar 2 or Mar 3).
fn days_rolling(year: i64, month: i64, day: i64) -> Option<i64> {
    let first = vix_civil_date::days_from_civil(year, month, 1)?;
    first.checked_add(day.checked_sub(1)?)
}

/// `days` moved by `n` units (`d`, `w`, `m`, `y`).
fn add_units(days: i64, n: i64, unit: &str) -> Option<i64> {
    match unit {
        "d" => days.checked_add(n),
        "w" => days.checked_add(n.checked_mul(7)?),
        "m" | "y" => {
            let (y, m, d) = vix_civil_date::civil_from_days(days)?;
            let months = if unit == "m" { n } else { n.checked_mul(12)? };
            let zero_based = m.checked_sub(1)?.checked_add(months)?;
            let ny = y.checked_add(zero_based.div_euclid(12))?;
            let nm = zero_based.rem_euclid(12).checked_add(1)?;
            days_rolling(ny, nm, d)
        }
        _ => None,
    }
}

/// The new date of a timestamp dated `days` with repeater `kind` (`+`,
/// `++`, `.+`), `n` and `unit`, done on `today`: `+` adds the
/// interval once; `++` adds it until the date is after today (at least
/// once); `.+` counts it from today.
fn repeat_date(days: i64, kind: &str, n: i64, unit: &str, today: i64) -> Option<i64> {
    match kind {
        "+" => add_units(days, n, unit),
        ".+" => add_units(today, n, unit),
        _ => {
            let mut next = add_units(days, n, unit)?;
            // A bound on the catch-up: one step per interval since the date
            // (at least a day each), so a far-past date cannot loop for ever.
            let steps = today.checked_sub(days)?.max(0).checked_add(2)?;
            for _ in 0..steps {
                if next > today {
                    break;
                }
                next = add_units(next, n, unit)?;
            }
            Some(next)
        }
    }
}

/// [`crate::cycle_todo`], and when that marks a task done whose planning
/// line has a repeating timestamp, Org's repeat instead (T1011): each
/// repeating `SCHEDULED:`/`DEADLINE:` date moves on by its repeater (its
/// weekday rewritten, time, repeater and warning kept), the keyword goes
/// back to `TODO`, `:LAST_REPEAT:` records `now`, and a state line
/// (`- State "DONE" from "TODO" [now]`) is logged under the entry, as
/// Org's default `org-log-repeat` does. `now` is an Org timestamp body,
/// `YYYY-MM-DD Dow HH:MM`. `None` if `line` is not a headline.
#[must_use]
pub fn cycle_todo_at(text: &str, line: usize, now: &str) -> Option<String> {
    let cycled = crate::cycle_todo(text, line)?;
    let lines: Vec<&str> = cycled.split('\n').collect();
    let head = *lines.get(line)?;
    let (_, rest) = head.split_at_checked(next(headline_level(head)?))?;
    let (keyword, _) = split_keyword(rest);
    if keyword.trim() != DONE {
        return Some(cycled);
    }
    let planning = next(line);
    let Some(plan_line) = lines
        .get(planning)
        .copied()
        .filter(|l| crate::properties_and_dates::is_planning(l))
    else {
        return Some(cycled);
    };
    let Some(repeating) = REPEATING.as_ref() else {
        return Some(cycled);
    };
    if !repeating.is_match(plan_line) {
        return Some(cycled);
    }
    let (y, m, d) = crate::properties_and_dates::parse_ymd(now.get(..10)?)?;
    let today = vix_civil_date::days_from_civil(y, m, d)?;
    let mut failed = false;
    let moved = repeating.replace_all(plan_line, |c: &regex::Captures<'_>| {
        let stamp = (|| {
            let (y, m, d) = crate::properties_and_dates::parse_ymd(c.get(1)?.as_str())?;
            let old = vix_civil_date::days_from_civil(y, m, d)?;
            let n: i64 = c.get(4)?.as_str().parse().ok()?;
            let new = repeat_date(old, c.get(3)?.as_str(), n, c.get(5)?.as_str(), today)?;
            let (ny, nm, nd) = vix_civil_date::civil_from_days(new)?;
            Some(format!(
                "<{ny:04}-{nm:02}-{nd:02} {}{} {}{}{}{}>",
                crate::properties_and_dates::weekday_name(new),
                c.get(2).map_or("", |t| t.as_str()),
                c.get(3)?.as_str(),
                n,
                c.get(5)?.as_str(),
                c.get(6).map_or("", |w| w.as_str()),
            ))
        })();
        stamp.unwrap_or_else(|| {
            failed = true;
            c.get(0).map_or(String::new(), |s| s.as_str().to_string())
        })
    });
    if failed {
        return Some(cycled);
    }
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    *out.get_mut(planning)? = moved.into_owned();
    *out.get_mut(line)? = set_headline_keyword(head, TODO);
    let repeated = crate::set_property(&out.join("\n"), line, "LAST_REPEAT", &format!("[{now}]"))?;
    let mut lines: Vec<String> = repeated.split('\n').map(str::to_string).collect();
    // The state line goes after the planning line and the property drawer.
    let mut at = next(planning);
    if owned_at(&lines, at).trim() == ":PROPERTIES:" {
        while at < lines.len() && owned_at(&lines, at).trim() != ":END:" {
            at = next(at);
        }
        at = next(at);
    }
    let indent = " ".repeat(next(headline_level(head)?));
    let state = format!(
        "{indent}- State {:<12} from {:<12} [{now}]",
        "\"DONE\"", "\"TODO\""
    );
    lines.insert(at.min(lines.len()), state);
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One task through `cycle_todo_at` on 2026-12-14 at 09:00.
    fn repeat(text: &str) -> String {
        cycle_todo_at(text, 0, "2026-12-14 Mon 09:00").expect("a headline")
    }

    /// The planning line of a repeated task.
    fn planning_of(text: &str) -> String {
        repeat(text)
            .split('\n')
            .nth(1)
            .unwrap_or_default()
            .to_string()
    }

    /// T1011: `+1w` moves the date a week, the task goes back to `TODO`,
    /// `:LAST_REPEAT:` and a state line record the repeat, as Org does.
    #[test]
    fn a_weekly_task_done_moves_on_a_week_and_logs_it() {
        assert_eq!(
            repeat("* TODO Water\nSCHEDULED: <2026-12-10 Thu +1w>\nbody\n"),
            "* TODO Water\nSCHEDULED: <2026-12-17 Thu +1w>\n:PROPERTIES:\n\
             :LAST_REPEAT: [2026-12-14 Mon 09:00]\n:END:\n\
             \x20 - State \"DONE\"       from \"TODO\"       [2026-12-14 Mon 09:00]\nbody\n"
        );
    }

    /// T1011: the three repeater kinds: `+` once from the old date, `++`
    /// until after today, `.+` from today.
    #[test]
    fn the_three_repeaters_count_from_the_old_date_past_today_and_from_today() {
        let p = |stamp: &str| {
            planning_of(&format!("* TODO t\nSCHEDULED: {stamp}")).replace("SCHEDULED: ", "")
        };
        assert_eq!(p("<2026-12-01 Tue +1d>"), "<2026-12-02 Wed +1d>");
        assert_eq!(p("<2026-12-01 Tue ++1d>"), "<2026-12-15 Tue ++1d>");
        assert_eq!(p("<2026-12-01 Tue ++1w>"), "<2026-12-15 Tue ++1w>");
        assert_eq!(p("<2026-12-01 Tue .+2d>"), "<2026-12-16 Wed .+2d>");
        assert_eq!(p("<2026-11-14 Sat .+1m>"), "<2027-01-14 Thu .+1m>");
    }

    /// T1011: a month past a short month's end rolls over, as Emacs's date
    /// arithmetic does; a year from a leap day is the first of March.
    #[test]
    fn month_ends_and_leap_days_roll_over() {
        let p = |stamp: &str| {
            planning_of(&format!("* TODO t\nDEADLINE: {stamp}")).replace("DEADLINE: ", "")
        };
        assert_eq!(p("<2024-01-31 Wed +1m>"), "<2024-03-02 Sat +1m>");
        assert_eq!(p("<2025-01-31 Fri +1m>"), "<2025-03-03 Mon +1m>");
        assert_eq!(p("<2024-02-29 Thu +1y>"), "<2025-03-01 Sat +1y>");
        assert_eq!(p("<2026-12-20 Sun +1y>"), "<2027-12-20 Mon +1y>");
    }

    /// T1011: a time, a time range and a warning cookie are kept; both
    /// planning dates move.
    #[test]
    fn times_ranges_warnings_and_both_planning_dates_are_kept() {
        assert_eq!(
            planning_of(
                "* TODO t\nSCHEDULED: <2026-12-10 Thu 09:30 +1w> DEADLINE: <2026-12-11 Fri 10:00-11:00 +1w -2d>"
            ),
            "SCHEDULED: <2026-12-17 Thu 09:30 +1w> DEADLINE: <2026-12-18 Fri 10:00-11:00 +1w -2d>"
        );
    }

    /// Without a repeater, or when the cycle does not reach `DONE`, the task
    /// cycles as before.
    #[test]
    fn a_task_without_a_repeater_is_just_done() {
        assert_eq!(
            repeat("* TODO t\nSCHEDULED: <2026-12-10 Thu>"),
            "* DONE t\nSCHEDULED: <2026-12-10 Thu>"
        );
        assert_eq!(
            repeat("* t\nSCHEDULED: <2026-12-10 Thu +1w>"),
            "* TODO t\nSCHEDULED: <2026-12-10 Thu +1w>"
        );
        assert_eq!(repeat("* TODO t"), "* DONE t");
        assert_eq!(
            cycle_todo_at("no headline", 0, "2026-12-14 Mon 09:00"),
            None
        );
    }
}
