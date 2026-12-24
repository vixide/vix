//! The Copy commands of the Edit menu. `edit.copy` copies the selection.
//! The other two say where it is (T1084): `edit.copy_location` copies
//! `path:line` or `path:start-end`, and `edit.copy_with_location` copies that
//! line and the selected text in a fenced block. See
//! `crates/vix-editor/spec/copy-location/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use super::App;
use crate::editor::Tab;
use crate::editor_core::actions::Copy as CopyAction;
use crate::geo::Geo as _;

/// One place to copy: its first and last line (1-based) and its text.
struct Place {
    /// The first line, 1-based.
    first: usize,
    /// The last line, 1-based; the first one for a single line.
    last: usize,
    /// The selected text, or the whole line without a selection.
    text: String,
}

/// The selections of `tab` in buffer order, or the line of each caret when
/// nothing is selected.
fn places(tab: &Tab) -> Vec<Place> {
    let code = tab.editor.code_ref();
    let mut ranges = tab.editor.caret_selections();
    if ranges.is_empty() {
        let mut lines: Vec<usize> = tab
            .editor
            .caret_positions()
            .into_iter()
            .map(|at| code.char_to_line(at))
            .collect();
        lines.sort_unstable();
        lines.dedup();
        ranges = lines
            .into_iter()
            .map(|line| {
                let next = line.plus(1);
                let end = if next < code.len_lines() {
                    code.line_to_char(next)
                } else {
                    code.len()
                };
                (code.line_to_char(line), end)
            })
            .collect();
    }
    ranges.sort_unstable();
    ranges
        .into_iter()
        .map(|(start, end)| {
            let first = code.char_to_line(start);
            let last = code.char_to_line(end);
            // A selection that ends before a line's first character does not
            // reach into that line.
            let last = if last > first && code.line_to_char(last) == end {
                last.minus(1)
            } else {
                last
            };
            Place {
                first: first.plus(1),
                last: last.plus(1),
                text: tab.editor.get_content_slice(start, end),
            }
        })
        .collect()
}

/// `path:line`, or `path:first-last` for several lines.
fn location(path: &str, place: &Place) -> String {
    if place.first == place.last {
        format!("{path}:{}", place.first)
    } else {
        format!("{path}:{}-{}", place.first, place.last)
    }
}

/// `text` in a Markdown code block tagged `language`. The fence is longer than
/// any run of backticks in the text, so the text cannot close it.
fn fenced(language: &str, text: &str) -> String {
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest.plus(1).max(3));
    let newline = if text.ends_with('\n') { "" } else { "\n" };
    format!("{fence}{language}\n{text}{newline}{fence}")
}

impl App {
    /// Copy the selection, and remember it in the clipboard history.
    pub(super) fn copy_selection(&mut self) {
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        let copied = tab.editor.get_selection_text();
        tab.editor.apply(CopyAction {});
        self.record_clipboard(copied);
    }

    /// Copy the location of each selection (or caret line) of the active tab,
    /// one per line; with `text`, each followed by its text in a code block.
    pub(super) fn copy_location(&mut self, text: bool) {
        let Some(tab) = self.editor.active_tab().filter(|t| !t.is_image()) else {
            return;
        };
        let path = tab.path.as_ref().map_or_else(
            || t!("ui.untitled").to_string(),
            |p| self.palette_rel(p, self.root.to_str()).into_owned(),
        );
        let places = places(tab);
        let locations: Vec<String> = places.iter().map(|p| location(&path, p)).collect();
        let copied = if text {
            let language = tab.editor.language();
            locations
                .iter()
                .zip(&places)
                .map(|(at, place)| format!("{at}\n{}", fenced(language, &place.text)))
                .collect::<Vec<_>>()
                .join("\n\n")
        } else {
            locations.join("\n")
        };
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.copy_to_clipboard(&copied);
        }
        self.record_clipboard(Some(copied));
        self.status = t!("status.location_copied", location = locations.join(", ")).to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::fenced;
    use crate::app::App;
    use crate::app::cov4::{app_at, temp};

    /// An App on a workspace holding `src/a.rs` with `text`, that file open.
    fn app_on(name: &str, text: &str) -> App {
        let dir = temp(name);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let file = dir.join("src").join("a.rs");
        std::fs::write(&file, text).unwrap();
        let mut app = app_at(&dir);
        app.open_path(&file, false);
        app
    }

    /// Select `start..end` (characters) and run `action`; what was copied.
    fn copied(app: &mut App, selection: Option<(usize, usize)>, action: &str) -> String {
        let editor = &mut app.editor.active_tab_mut().unwrap().editor;
        editor.clear_carets();
        editor.set_selection(None);
        if let Some((start, end)) = selection {
            editor.set_selection_range(start, end);
        }
        app.run_action(action);
        app.clipboard_ring.first().cloned().unwrap()
    }

    const TEXT: &str = "one\ntwo\nthree\n";

    #[test]
    fn location_names_the_lines_relative_to_the_workspace() {
        let mut app = app_on("t1084-loc", TEXT);
        let at = "edit.copy_location";
        assert_eq!(copied(&mut app, Some((0, 2)), at), "src/a.rs:1");
        assert_eq!(copied(&mut app, Some((1, 6)), at), "src/a.rs:1-2");
        // Up to column 0 of line 3: line 3 is not part of it.
        assert_eq!(copied(&mut app, Some((0, 8)), at), "src/a.rs:1-2");
        assert_eq!(copied(&mut app, Some((0, 4)), at), "src/a.rs:1");
        // Backwards is the same place.
        assert_eq!(copied(&mut app, Some((6, 1)), at), "src/a.rs:1-2");
        assert_eq!(
            app.status,
            t!("status.location_copied", location = "src/a.rs:1-2").to_string()
        );
        assert!(!app.editor.active_tab().unwrap().dirty);
    }

    #[test]
    fn without_a_selection_the_cursor_line_is_the_place() {
        let mut app = app_on("t1084-line", TEXT);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(5);
        assert_eq!(copied(&mut app, None, "edit.copy_location"), "src/a.rs:2");
        assert_eq!(
            copied(&mut app, None, "edit.copy_with_location"),
            "src/a.rs:2\n```rust\ntwo\n```"
        );
        // The empty line after the last newline is a place too.
        app.editor.active_tab_mut().unwrap().editor.set_cursor(14);
        assert_eq!(copied(&mut app, None, "edit.copy_location"), "src/a.rs:4");
    }

    #[test]
    fn the_text_follows_its_location_in_a_code_block() {
        let mut app = app_on("t1084-text", TEXT);
        assert_eq!(
            copied(&mut app, Some((4, 8)), "edit.copy_with_location"),
            "src/a.rs:2\n```rust\ntwo\n```"
        );
        assert_eq!(
            copied(&mut app, Some((5, 10)), "edit.copy_with_location"),
            "src/a.rs:2-3\n```rust\nwo\nth\n```"
        );
    }

    #[test]
    fn the_fence_is_longer_than_any_backticks_inside() {
        assert_eq!(fenced("text", "a `b` c"), "```text\na `b` c\n```");
        assert_eq!(
            fenced("markdown", "```\nx\n```\n"),
            "````markdown\n```\nx\n```\n````"
        );
        assert_eq!(fenced("text", ""), "```text\n\n```");
    }

    #[test]
    fn several_carets_are_copied_in_buffer_order() {
        let mut app = app_on("t1084-carets", TEXT);
        let editor = &mut app.editor.active_tab_mut().unwrap().editor;
        editor.set_caret_anchors(&[(11, 8), (3, 0)]);
        app.run_action("edit.copy_location");
        assert_eq!(app.clipboard_ring[0], "src/a.rs:1\nsrc/a.rs:3");
        app.run_action("edit.copy_with_location");
        assert_eq!(
            app.clipboard_ring[0],
            "src/a.rs:1\n```rust\none\n```\n\nsrc/a.rs:3\n```rust\nthr\n```"
        );
    }

    #[test]
    fn an_untitled_or_read_only_buffer_works_and_no_tab_copies_nothing() {
        let dir = temp("t1084-untitled");
        let mut app = app_at(&dir);
        app.run_action("file.new");
        let untitled = t!("ui.untitled").to_string();
        assert_eq!(
            copied(&mut app, None, "edit.copy_location"),
            format!("{untitled}:1")
        );
        app.editor.active_tab_mut().unwrap().read_only = true;
        app.clipboard_ring.clear();
        app.run_action("edit.copy_location");
        assert_eq!(app.clipboard_ring.len(), 1);
        app.editor.tabs.clear();
        app.clipboard_ring.clear();
        app.run_action("edit.copy_location");
        assert_eq!(app.clipboard_ring, Vec::<String>::new());
    }
}
