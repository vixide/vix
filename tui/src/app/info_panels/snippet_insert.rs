//! Inserting a snippet body at the cursor, with its variables resolved and its
//! line breaks written the way the buffer's are (T1123), then arming the
//! tabstop session.

use crate::app::App;

impl App {
    /// Insert a snippet `body` (with `$1`/`${1:…}`/`$0` tabstops) at the cursor.
    /// Places the cursor at the first tabstop and arms a [`SnippetSession`] so Tab
    /// walks the rest; with no tabstops it is a plain insert.
    ///
    /// The body's variables (`$TM_FILENAME`, `${CURRENT_YEAR}`, …, T802)
    /// resolve from the App's state now.
    pub(in crate::app) fn insert_snippet_body(&mut self, body: &str) {
        let vars = self.snippet_variables();
        self.insert_snippet_body_with(body, &vars);
    }

    /// [`App::insert_snippet_body`] with the variables already captured.
    pub(in crate::app) fn insert_snippet_body_with(
        &mut self,
        body: &str,
        vars: &dyn crate::snippet_tool::Variables,
    ) {
        // Line breaks take the buffer's ending before the tabstops are
        // counted (T1123).
        let body = self.editor.active_tab().map_or_else(
            || body.to_string(),
            |t| t.editor.with_line_ending(body).into_owned(),
        );
        let parsed = crate::snippet_tool::parse_with_variables(&body, vars);
        let area = self.layout.editor;
        // Insertion replaces any active selection, so the body begins at the
        // selection start (used by prefix expansion); otherwise at the cursor.
        let base = self
            .editor
            .active_tab_mut()
            .map_or(0, |t| match t.editor.get_selection() {
                Some(sel) if !sel.is_empty() => sel.sorted().0,
                _ => t.editor.get_cursor(),
            });
        if !self.editor.insert_str(&parsed.text, area) {
            return;
        }
        self.status = t!("status.snippet_inserted").to_string();
        self.start_snippet_session(base, &parsed.stops);
    }
}
