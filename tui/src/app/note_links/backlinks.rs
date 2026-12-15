//! Backlinks of a Markdown note with its unlinked mentions, and "link this
//! mention" (T1043): what a Markdown language server's references (its
//! backlinks) leave out.
//!
//! **Tools → Notes → Note Backlinks** (`notes.backlinks`) lists, for the
//! active `.md` note, the *linked* references (links in other notes that
//! resolve to it) and then the *unlinked* ones (its title or file stem as a
//! whole word in another note's prose), the split the Org-roam backlinks
//! compiler makes, in the static results list; Enter opens the place.
//! **Link This Mention** (`notes.link_mention`) turns the mention of a note's
//! title or name under the cursor into `[[Note]]` or `[[Note|words]]`. Both
//! read the one scan of the health check ([`vix_roam::markdown_links::notes`]).
//! Owning spec: `crates/vix-roam/spec/index.md` ("Markdown notes").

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

use vix_roam::markdown_links::notes::{Scan, mention_at};

use super::health::NoteTexts;
use crate::app::App;
use crate::workspace_search::{Flags as WorkspaceFlags, Hit, WorkspaceSearch};

impl App {
    /// `notes.backlinks`: the active note's linked and unlinked references in
    /// the static results list.
    pub(in crate::app) fn notes_backlinks(&mut self) {
        let Some(here) = self.active_note() else {
            self.status = t!("status.notes_not_note").to_string();
            return;
        };
        let NoteTexts { notes, texts } = self.note_texts();
        let scan = Scan::new(&notes, texts);
        let title = scan.title(&here).map_or_else(
            || {
                here.file_stem()
                    .map_or_default(|s| s.to_string_lossy().into_owned())
            },
            str::to_string,
        );
        let linked = scan.linked(&here);
        let unlinked = scan.unlinked(&here);
        if linked.is_empty() && unlinked.is_empty() {
            self.status = t!("status.notes_no_backlinks", title = title).to_string();
            return;
        }
        let mut hits: Vec<Hit> = linked
            .iter()
            .map(|s| self.note_hit(&notes, s, t!("ui.notes_linked", text = s.text).to_string()))
            .collect();
        hits.extend(unlinked.iter().map(|s| {
            self.note_hit(
                &notes,
                s,
                t!("ui.notes_unlinked", text = s.text).to_string(),
            )
        }));
        let mut ps = WorkspaceSearch::new(false);
        ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
        ps.title = Some(t!("ui.results_note_backlinks", title = title).to_string());
        ps.status = t!(
            "status.notes_backlinks",
            linked = linked.len(),
            unlinked = unlinked.len(),
            title = title
        )
        .to_string();
        ps.hits = hits;
        self.workspace_search = Some(ps);
    }

    /// `notes.link_mention`: link the mention of a note's title or file stem
    /// under the cursor (one undoable edit).
    pub(in crate::app) fn notes_link_mention(&mut self) {
        if self.active_note().is_none() {
            self.status = t!("status.notes_not_note").to_string();
            return;
        }
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").to_string();
            return;
        }
        let Some((text, at)) = self.cursor_text() else {
            return;
        };
        let NoteTexts { notes, texts } = self.note_texts();
        let names = Scan::new(&notes, texts).names();
        let Some(edit) = mention_at(&text, at, &names) else {
            self.status = t!("status.notes_no_mention").to_string();
            return;
        };
        let chars = |b: usize| text.get(..b).map_or(0, |s| s.chars().count());
        let (start, end) = (chars(edit.range.start), chars(edit.range.end));
        self.replace_range_chars(start, end, &edit.text);
        self.status = t!("status.notes_mention_linked", link = edit.text).to_string();
    }
}

#[cfg(test)]
mod tests;
