//! The agenda as Org lays it out (T1012): `org.agenda` shows
//! `vix_org::agenda_view` for a week from today, and in the agenda buffer
//! `d`, `w` and `m` show a day, a week or the month, `f` and `b` move
//! forward and back a span, and `.` goes back to today, as Org's agenda keys
//! do.

use crate::app::{AgendaKind, AgendaView, App};

/// The date `days` days after `(y, m, d)` (before, for a negative count).
fn shift(date: (i64, i64, i64), days: i64) -> (i64, i64, i64) {
    vix_civil_date::days_from_civil(date.0, date.1, date.2)
        .and_then(|n| vix_civil_date::civil_from_days(n.saturating_add(days)))
        .unwrap_or(date)
}

/// The 1st of the month `months` months after the month of `date`, and how
/// many days that month has.
fn month(date: (i64, i64, i64), months: i64) -> ((i64, i64, i64), usize) {
    let index = date
        .0
        .saturating_mul(12)
        .saturating_add(date.1.saturating_sub(1))
        .saturating_add(months);
    let first = (
        index.div_euclid(12),
        index.rem_euclid(12).saturating_add(1),
        1,
    );
    let next = shift(first, 31);
    let days = vix_civil_date::days_from_civil(next.0, next.1, 1)
        .zip(vix_civil_date::days_from_civil(first.0, first.1, 1))
        .map_or(30, |(a, b)| a.saturating_sub(b));
    (first, usize::try_from(days).unwrap_or(30))
}

impl App {
    /// Today as `(year, month, day)`.
    fn agenda_today() -> (i64, i64, i64) {
        let now = jiff::ZonedDateTime::now();
        (
            i64::from(now.year()),
            i64::from(now.month()),
            i64::from(now.day()),
        )
    }

    /// Weekly agenda (Org agenda `a`): a week from today.
    pub(super) fn org_agenda(&mut self) {
        self.open_view(&AgendaKind::Weekly {
            start: Self::agenda_today(),
            days: 7,
        });
        self.agenda_span_status();
    }

    /// The status line for a span agenda: its item count and the keys that
    /// change it, since they are single letters with no menu of their own.
    fn agenda_span_status(&mut self) {
        let count = self.agenda.as_ref().map_or(0, |v| v.items.len());
        self.status = t!("status.org_agenda_span_keys", count = count).to_string();
    }

    /// The agenda buffer and its view for `days` days from `start`.
    pub(super) fn span_view(
        &self,
        start: (i64, i64, i64),
        days: usize,
    ) -> (String, AgendaView, usize) {
        let gathered = self.org_agenda_files();
        let files: Vec<(String, String)> = gathered
            .iter()
            .map(|(_, n, c)| (n.clone(), c.clone()))
            .collect();
        let width = usize::from(self.layout.editor.width).max(40);
        let (text, map) = crate::org::agenda_view_mapped(
            &files,
            start,
            days,
            Self::agenda_today(),
            width,
            i64::from(self.settings.org_deadline_warning_days),
        );
        let mut items = Vec::new();
        let line_map = map
            .into_iter()
            .map(|at| {
                let (file, line) = at?;
                items.push((gathered.get(file)?.0.clone(), line));
                Some(items.len().saturating_sub(1))
            })
            .collect();
        let count = items.len();
        let view = AgendaView {
            kind: AgendaKind::Weekly { start, days },
            items,
            line_map,
            rendered: text.clone(),
        };
        (text, view, count)
    }

    /// An agenda key in the agenda buffer: `d`/`w`/`m` set the span, `f`/`b`
    /// move by it, `.` goes to today. `true` when it acted.
    pub(super) fn agenda_span_key(&mut self, key: char) -> bool {
        let Some(AgendaKind::Weekly { start, days }) = self.agenda.as_ref().map(|v| v.kind.clone())
        else {
            return false;
        };
        let showing = self
            .editor
            .active_tab()
            .is_some_and(|t| self.agenda.as_ref().is_some_and(|v| v.rendered == t.text()));
        if !showing {
            return false;
        }
        let is_month = days >= 28 && start.2 == 1 && month(start, 0).1 == days;
        let step = i64::try_from(days).unwrap_or(7);
        let (start, days) = match key {
            'd' => (start, 1),
            'w' => (start, 7),
            'm' => month(start, 0),
            'f' if is_month => month(start, 1),
            'b' if is_month => month(start, -1),
            'f' => (shift(start, step), days),
            'b' => (shift(start, step.saturating_neg()), days),
            '.' if is_month => month(Self::agenda_today(), 0),
            '.' => (Self::agenda_today(), days),
            _ => return false,
        };
        if let Some(view) = self.agenda.as_mut() {
            view.kind = AgendaKind::Weekly { start, days };
        }
        self.rebuild_agenda(0);
        self.agenda_span_status();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{month, shift};
    use crate::app::App;
    use crate::settings::Settings;

    /// The agenda opens on a week from today; `d`, `m`, `w`, `f`, `b` and `.`
    /// change the span in the agenda buffer.
    #[test]
    fn the_span_keys_change_the_agenda() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-agenda-span-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("w.org"),
            "* TODO Old\nDEADLINE: <2000-01-03 Mon>\n",
        )
        .unwrap();
        let mut app =
            App::new(dir.clone(), Settings::default()).with_session_path(dir.join("s.toml"));
        app.build_file_index();
        app.org_action("org.agenda");
        let head = |app: &App| {
            app.editor
                .active_tab()
                .unwrap()
                .text()
                .lines()
                .next()
                .unwrap()
                .to_string()
        };
        let first_day = |app: &App| {
            app.editor
                .active_tab()
                .unwrap()
                .text()
                .lines()
                .nth(1)
                .unwrap()
                .to_string()
        };
        assert!(head(&app).starts_with("Week-agenda"), "{}", head(&app));
        let hint = |app: &App| app.status.contains("d ") && app.status.contains("f/b");
        assert!(hint(&app), "the status names the span keys: {}", app.status);
        let today = first_day(&app);
        assert!(app.agenda_span_key('d'));
        assert!(head(&app).starts_with("Day-agenda"));
        assert!(hint(&app), "and still does after a span key");
        assert!(app.agenda_span_key('f'));
        assert_ne!(first_day(&app), today, "f moves a day on");
        assert!(app.agenda_span_key('.'));
        assert_eq!(first_day(&app), today, ". comes back to today");
        assert!(app.agenda_span_key('m'));
        assert!(head(&app).starts_with("Month-agenda"), "{}", head(&app));
        assert!(app.agenda_span_key('w'));
        assert!(app.agenda_span_key('b'));
        assert!(head(&app).starts_with("Week-agenda"));
        assert!(!app.agenda_span_key('x'), "other keys pass through");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn months_and_shifts() {
        assert_eq!(month((2026, 12, 14), 0), ((2026, 12, 1), 31));
        assert_eq!(month((2026, 12, 14), 1), ((2027, 1, 1), 31));
        assert_eq!(month((2026, 3, 9), -1), ((2026, 2, 1), 28));
        assert_eq!(month((2028, 2, 9), 0), ((2028, 2, 1), 29));
        assert_eq!(shift((2026, 12, 30), 7), (2027, 1, 6));
    }
}
