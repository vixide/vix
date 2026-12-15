//! Following a Markdown link without a server, and creating the note it
//! names (T1043).
//!
//! **Go to Definition** (`nav.goto_definition`, moved here from `app.rs` so
//! the fallback fits the length ratchet) first looks for a Markdown link
//! under the cursor in a `.md` note: a link to a heading or `^block` of the
//! same note jumps there; a link to a note that exists is followed by the
//! language server when one handles the file (markdown-oxide and Marksman
//! do), else by Vix, landing on the heading or `^block` line it names; a
//! link to a note that does not exist opens a prompt seeded with the path
//! to create (`PromptKind::NoteCreate`), in a writable project only, since
//! neither server creates a note on follow. Anything else (a URL, no link)
//! goes on to the server or the keyword search as before. Owning spec:
//! `crates/vix-roam/spec/index.md` ("Markdown notes").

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

use std::path::{Path, PathBuf};

use vix_roam::markdown_links::notes::{fragment_line, link_at, new_note_path, new_note_text};
use vix_roam::markdown_links::{Notes, is_markdown};

use crate::app::{App, Focus, Prompt, PromptKind};
use crate::workspace_search::{Flags as WorkspaceFlags, WorkspaceSearch};

impl App {
    /// Go to the definition of the symbol under the cursor: in a Markdown
    /// note, follow the link under the cursor first ([`App::follow_note_link`]);
    /// else ask the language server when one handles the file, otherwise
    /// fall back to a keyword-based text search of the indexed workspace.
    /// One hit jumps straight there; several open a static result list.
    pub(in crate::app) fn goto_definition(&mut self) {
        if self.follow_note_link() {
            return;
        }
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_definition(&path, line, character);
            return;
        }
        let Some(symbol) = self.symbol_under_cursor() else {
            self.messages.warn(t!("msg.no_symbol"));
            return;
        };
        self.build_file_index();
        let hits = self.find_definitions(&symbol);
        match hits.as_slice() {
            [] => self
                .messages
                .warn(t!("msg.no_definition", symbol = symbol).to_string()),
            [first] => {
                let (path, line, col) = (first.path.clone(), first.line, first.col);
                self.jump_to_note(&path, line, col);
                self.status = t!("status.definition_of", symbol = symbol).to_string();
            }
            _ => {
                let n = hits.len();
                let mut ps = WorkspaceSearch::new(false);
                ps.query.clone_from(&symbol);
                ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
                ps.hits = hits;
                ps.status = t!("status.definitions_n", n = n, symbol = symbol).to_string();
                self.workspace_search = Some(ps);
            }
        }
    }

    /// Open `path` at `line` and `col` (both from 1), recording the jump.
    pub(in crate::app) fn jump_to_note(&mut self, path: &Path, line: usize, col: usize) {
        let path = path.to_path_buf();
        self.with_jump(|s| {
            if s.open_target(&path) {
                let area = s.editor_view();
                s.editor.goto(line, Some(col), area);
            }
            s.focus = Focus::Editor;
        });
    }

    /// The active tab's text and the cursor's byte offset in it.
    pub(in crate::app) fn cursor_text(&self) -> Option<(String, usize)> {
        let tab = self.editor.active_tab()?;
        let text = tab.text();
        let cur = tab.editor.get_cursor();
        let at = text.char_indices().nth(cur).map_or(text.len(), |(b, _)| b);
        Some((text, at))
    }

    /// The active tab's path when it is a Markdown note, canonical.
    pub(in crate::app) fn active_note(&self) -> Option<PathBuf> {
        self.active_path()
            .filter(|p| is_markdown(p))
            .map(|p| Self::canonical_target(&p))
    }

    /// Follow the Markdown link under the cursor of a Markdown note, as the
    /// module doc says. Returns whether it acted (followed, prompted or
    /// refused); `false` leaves Go to Definition to the server or the search.
    pub(in crate::app) fn follow_note_link(&mut self) -> bool {
        let Some(here) = self.active_note() else {
            return false;
        };
        let Some((text, at)) = self.cursor_text() else {
            return false;
        };
        let Some(link) = link_at(&text, at) else {
            return false;
        };
        let fragment = link.fragment.clone().filter(|f| !f.trim().is_empty());
        if link.path.trim().is_empty() {
            let Some(frag) = fragment else {
                return false;
            };
            match fragment_line(&text, &frag) {
                Some(row) => self.jump_to_note(&here, row, 1),
                None => self.status = t!("status.note_no_fragment", fragment = frag).to_string(),
            }
            return true;
        }
        let (root, files) = self.walk_note_files();
        let notes = Notes::new(root, files.into_iter().chain([here.clone()]));
        if let Some(target) = notes.resolve(&here, &link) {
            if self.active_path().is_some_and(|p| self.lsp.handles(&p)) {
                return false;
            }
            let row = fragment
                .zip(self.note_text(&target))
                .and_then(|(f, t)| fragment_line(&t, &f))
                .unwrap_or(1);
            self.jump_to_note(&target, row, 1);
            return true;
        }
        let Some(new) = new_note_path(&notes, &here, &link) else {
            return false;
        };
        let rel = self.note_rel(&notes, &new);
        if !self.note_writable(&new) {
            self.status = t!("status.notes_read_only", path = rel).to_string();
            return true;
        }
        self.prompt = Some(
            Prompt::new(PromptKind::NoteCreate, t!("prompt.note_create").to_string())
                .with_input(rel),
        );
        true
    }

    /// Whether a note may be created at `path`: no `read_only_paths` pattern
    /// matches it and the nearest folder of it that exists is writable.
    fn note_writable(&self, path: &Path) -> bool {
        if self.editor.read_only_paths.matches(path) {
            return false;
        }
        let auth = crate::authority::current();
        path.ancestors()
            .skip(1)
            .find_map(|dir| auth.metadata(dir).ok())
            .is_some_and(|m| m.is_dir() && !m.readonly)
    }

    /// The answer to the create-note prompt: create the note at `input` (from
    /// the project root) with a heading naming it, and open it; a note that
    /// exists by now is just opened.
    pub(in crate::app) fn create_note(&mut self, input: &str) {
        let raw = input.trim();
        if raw.is_empty() {
            return;
        }
        let path = self.resolve(raw);
        if crate::authority::current().exists(&path) {
            self.open_path(&path, false);
            return;
        }
        if !self.note_writable(&path) {
            self.status = t!("status.notes_read_only", path = raw).to_string();
            return;
        }
        if self.roam_write_and_open(&path, &new_note_text(&path)) {
            self.status = t!("status.note_created", path = raw).to_string();
        }
    }
}
