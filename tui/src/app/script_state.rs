//! The App's state as JSON, for a scripted session's `state` command
//! (T1037; `spec/test`, "The state dump"): what an agent or a test needs
//! to know where the session is (focus, tabs, cursor, overlays, prompt,
//! status) without reading the screen. The schema is versioned: a field is
//! only ever added, and a change of meaning bumps [`STATE_VERSION`].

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

use serde_json::{Value, json};

use super::App;
use super::overlays::OVERLAYS;

/// The version of the state dump's schema.
pub const STATE_VERSION: u32 = 1;

/// `CamelCase` to `snake_case`: an overlay, prompt or focus name as the dump
/// writes it.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

impl App {
    /// The App's state as pretty-printed JSON (schema [`STATE_VERSION`],
    /// `spec/test`, "The state dump"), for a screen of `width` × `height`
    /// cells. Paths inside the workspace are relative to it, with `/`.
    #[must_use]
    pub fn script_state_json(&self, width: u16, height: u16) -> String {
        let path = |p: &std::path::Path| {
            p.strip_prefix(&self.root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        let tabs: Vec<Value> = self
            .editor
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                json!({
                    "path": tab.path.as_deref().map(path),
                    "dirty": tab.dirty,
                    "active": i == self.editor.active,
                })
            })
            .collect();
        let cursor = self.editor.active_tab().map(|tab| {
            let code = tab.editor.code_ref();
            let line = tab.editor.cursor_line();
            let column = tab
                .editor
                .get_cursor()
                .saturating_sub(code.line_to_char(line));
            json!({ "line": line.saturating_add(1), "column": column.saturating_add(1) })
        });
        let overlays: Vec<String> = OVERLAYS
            .iter()
            .filter(|o| (o.open)(self))
            .map(|o| snake(&format!("{:?}", o.id)))
            .collect();
        let prompt = self
            .prompt
            .as_ref()
            .map(|p| json!({ "kind": snake(&format!("{:?}", p.kind)), "input": p.input }));
        #[cfg(feature = "terminal")]
        let terminals = self.terminal_count();
        #[cfg(not(feature = "terminal"))]
        let terminals = 0_usize;
        let panes = self
            .editor
            .split_root
            .as_ref()
            .map_or(1, crate::pane_tree::Pane::leaf_count);
        let state = json!({
            "version": STATE_VERSION,
            "size": { "width": width, "height": height },
            "root": self.root.to_string_lossy(),
            "focus": snake(&format!("{:?}", self.focus)),
            "tabs": tabs,
            "active_tab": (!self.editor.tabs.is_empty()).then_some(self.editor.active),
            "cursor": cursor,
            "panes": panes,
            "overlays": overlays,
            "prompt": prompt,
            "status": self.status,
            "messages": self.messages.items.len(),
            "terminals": terminals,
            "quit": self.flags.contains(super::AppFlags::SHOULD_QUIT),
        });
        serde_json::to_string_pretty(&state).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_snake_case() {
        assert_eq!(snake("CommandPalette"), "command_palette");
        assert_eq!(snake("Editor"), "editor");
        assert_eq!(snake("SaveAs"), "save_as");
    }
}
