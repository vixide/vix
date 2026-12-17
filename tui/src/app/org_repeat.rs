//! Cycling a TODO with Org's repeat (T1011): the App side of
//! `vix_org::cycle_todo_at`, which needs the current time.

use super::App;

impl App {
    /// [`crate::org::cycle_todo_at`] now: a repeating task marked done moves
    /// on to its next date instead (Cycle TODO and the agenda's `t`).
    pub(super) fn cycle_todo_now(text: &str, line: usize) -> Option<String> {
        crate::org::cycle_todo_at(text, line, &Self::org_timestamp())
    }
}

#[cfg(test)]
mod tests {
    use crate::app::cov4::{app_at, temp};

    /// T1011: Cycle TODO on a weekly task marks it done and moves it on a
    /// week, back to `TODO`; a task without a repeater is just done.
    #[test]
    fn cycle_todo_moves_a_repeating_task_on() {
        let dir = temp("org-repeat");
        let file = dir.join("r.org");
        std::fs::write(
            &file,
            "* TODO Water\nSCHEDULED: <2026-12-10 Thu +1w>\n* TODO Once\n",
        )
        .unwrap();
        let mut app = app_at(&dir);
        app.open_initial(&file);
        app.run_action("org.cycle_todo");
        let text = app.editor.active_tab().unwrap().text();
        assert!(
            text.starts_with("* TODO Water\nSCHEDULED: <2026-12-17 Thu +1w>\n"),
            "{text}"
        );
        assert!(text.contains(":LAST_REPEAT: ["), "{text}");
        assert!(
            text.contains("- State \"DONE\"       from \"TODO\""),
            "{text}"
        );
        let once = text.split('\n').position(|l| l == "* TODO Once").unwrap();
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(once);
        app.run_action("org.cycle_todo");
        assert!(
            app.editor
                .active_tab()
                .unwrap()
                .text()
                .contains("* DONE Once")
        );
    }
}
