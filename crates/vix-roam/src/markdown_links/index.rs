//! Lookups over a project's notes by name, built once (the notes health
//! check over 8,000 notes took 17 s): each note by its lower-case stem, the
//! name a wiki link gives, and by its lower-case path, for an inline link
//! that differs from the file only in case.

use super::{file_name, split_ext};
use std::collections::BTreeMap;

/// The notes (by index into the sorted relative paths) under each name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct NameIndex {
    by_stem: BTreeMap<String, Vec<usize>>,
    by_lower: BTreeMap<String, usize>,
}

impl NameIndex {
    /// The index of `files` (sorted, relative, `/`-separated).
    pub(super) fn of(files: &[String]) -> Self {
        let mut index = Self::default();
        for (i, f) in files.iter().enumerate() {
            index
                .by_stem
                .entry(split_ext(file_name(f)).0.to_lowercase())
                .or_default()
                .push(i);
            // The first in path order, as a search of the sorted list finds.
            index.by_lower.entry(f.to_lowercase()).or_insert(i);
        }
        index
    }

    /// The notes whose lower-case stem is `stem`.
    pub(super) fn stem(&self, stem: &str) -> &[usize] {
        self.by_stem.get(stem).map_or(&[], Vec::as_slice)
    }

    /// The first note whose lower-case path is `path`.
    pub(super) fn lower(&self, path: &str) -> Option<usize> {
        self.by_lower.get(path).copied()
    }
}
