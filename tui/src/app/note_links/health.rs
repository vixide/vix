//! The notes health check (T1045): one action, `notes.health_check`, lists
//! the broken wiki and relative links, links to a missing heading or
//! `^block`, orphan notes (no link in or out) and notes sharing a title in
//! the project's Markdown files, in the static results list, where Enter
//! opens the source at its line.
//!
//! The project is walked with the file index's rules (as link updates on
//! rename walk it, T1044) and scanned once by
//! [`vix_roam::markdown_links::notes::Scan`], the scan the backlinks and
//! unlinked mentions of T1043 read too. Owning spec:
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

use vix_roam::markdown_links::Notes;
use vix_roam::markdown_links::notes::{Issue, IssueKind, Scan, Spot};

use crate::app::App;
use crate::geo::Geo;
use crate::workspace_search::{Flags as WorkspaceFlags, Hit, WorkspaceSearch};

/// The project's notes and the text of each one that could be read.
pub(in crate::app) struct NoteTexts {
    /// The notes.
    pub(in crate::app) notes: Notes,
    /// Each readable note's path and text.
    pub(in crate::app) texts: Vec<(PathBuf, String)>,
}

impl App {
    /// The project's Markdown notes, walked with the file index's rules,
    /// and their texts (an unsaved tab's buffer, else the file).
    pub(in crate::app) fn note_texts(&self) -> NoteTexts {
        let (root, files) = self.walk_note_files();
        let notes = Notes::new(root, files);
        let texts = notes
            .files()
            .filter_map(|p| self.note_text(&p).map(|t| (p, t)))
            .collect();
        NoteTexts { notes, texts }
    }

    /// `path` as the results list shows it: from the project root, with `/`
    /// between folders on every platform (Windows too).
    pub(in crate::app) fn note_rel(&self, notes: &Notes, path: &Path) -> String {
        path.strip_prefix(notes.root()).map_or_else(
            |_| self.root_relative(path),
            |r| {
                r.components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/")
            },
        )
    }

    /// The results-list row for `spot` with the message `message`.
    pub(in crate::app) fn note_hit(&self, notes: &Notes, spot: &Spot, message: String) -> Hit {
        let rel = self.note_rel(notes, &spot.file);
        Hit {
            path: spot.file.clone(),
            display: format!("{rel}:{}: {message}", spot.line),
            rel,
            line: spot.line,
            col: spot.col.plus(1),
            text: message,
        }
    }

    /// What the results list says of `issue`.
    fn issue_message(issue: &Issue) -> String {
        match issue.kind {
            IssueKind::BrokenLink => t!("ui.notes_broken_link", link = issue.detail),
            IssueKind::MissingFragment => t!("ui.notes_missing_fragment", link = issue.detail),
            IssueKind::Orphan => t!("ui.notes_orphan", title = issue.detail),
            _ => t!(
                "ui.notes_duplicate_title",
                title = issue.detail,
                n = issue.count
            ),
        }
        .to_string()
    }

    /// `notes.health_check`: list what is wrong with the project's notes in
    /// the static results list.
    pub(in crate::app) fn notes_health_check(&mut self) {
        let NoteTexts { notes, texts } = self.note_texts();
        if notes.is_empty() {
            self.status = t!("status.notes_none").to_string();
            return;
        }
        let scan = Scan::new(&notes, texts);
        let issues = scan.issues();
        if issues.is_empty() {
            self.status = t!("status.notes_healthy", notes = notes.len()).to_string();
            return;
        }
        let hits: Vec<Hit> = issues
            .iter()
            .map(|i| self.note_hit(&notes, &i.spot, Self::issue_message(i)))
            .collect();
        let mut ps = WorkspaceSearch::new(false);
        ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
        ps.title = Some(t!("ui.results_notes_health").to_string());
        ps.status = t!("status.notes_health_n", n = hits.len(), notes = notes.len()).to_string();
        ps.hits = hits;
        self.workspace_search = Some(ps);
    }
}

#[cfg(test)]
mod tests;
