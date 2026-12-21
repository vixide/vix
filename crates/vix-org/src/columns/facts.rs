//! What a column view needs from the whole file, worked out once per table
//! (T1018 follow-up): the file's TODO keyword sets (its `#+TODO:` lines) and
//! its category (`#+CATEGORY:` or the file name). Read per cell, both scanned
//! the whole file again for every row, so a 5,000-headline file took seconds.

use super::{
    HashMap, TodoSet, direct_children, file_category, keywords, line_at, parse_headline_parts,
    property_value_opt,
};
use std::cell::OnceCell;

/// The file-wide facts behind a column view's cells.
pub(super) struct FileFacts<'a> {
    lines: &'a [&'a str],
    sets: Vec<TodoSet>,
    /// The name the `FILE` column shows and the category falls back to.
    pub(super) file_name: Option<&'a str>,
    category: OnceCell<String>,
    /// Each headline's own or nearest ancestor's `CATEGORY` property, in one
    /// pass over the file the first time a category is asked for.
    inherited: OnceCell<HashMap<usize, Option<String>>>,
}

impl<'a> FileFacts<'a> {
    /// The facts of `lines`, read from `file_name`.
    pub(super) fn new(lines: &'a [&'a str], file_name: Option<&'a str>) -> Self {
        Self {
            lines,
            sets: keywords::sets_of_lines(lines),
            file_name,
            category: OnceCell::new(),
            inherited: OnceCell::new(),
        }
    }

    fn parts(&self, h: usize) -> (String, String, String) {
        parse_headline_parts(&self.sets, line_at(self.lines, h))
    }

    /// The `ITEM` column: the headline's title.
    pub(super) fn item_text(&self, h: usize) -> String {
        self.parts(h).2
    }

    /// The `TODO` column: the headline's keyword (`""` if none).
    pub(super) fn item_keyword(&self, h: usize) -> String {
        self.parts(h).0
    }

    /// The `PRIORITY` column, as `[#A]` (`""` if none).
    pub(super) fn item_priority(&self, h: usize) -> String {
        self.parts(h).1
    }

    /// The `CATEGORY` column: the nearest `CATEGORY` property, else the
    /// file's own category.
    pub(super) fn category(&self, h: usize) -> String {
        let inherited = self
            .inherited
            .get_or_init(|| inherited_categories(self.lines));
        inherited.get(&h).cloned().flatten().unwrap_or_else(|| {
            self.category
                .get_or_init(|| file_category(self.lines, self.file_name))
                .clone()
        })
    }

    /// The `BLOCKED` column: `"t"` when a direct child is not done.
    pub(super) fn blocked(&self, h: usize) -> String {
        let kids = direct_children(self.lines, h);
        if kids
            .iter()
            .any(|&k| !keywords::is_done(&self.sets, &self.item_keyword(k)))
        {
            "t".to_string()
        } else {
            String::new()
        }
    }
}

/// `columns::inherited_category` for every headline at once: walking down the
/// file with a stack of the open ancestors, so each headline is read once
/// instead of climbing back toward the top of the file for each. Shared by
/// the column view and the agenda.
pub(crate) fn inherited_categories(lines: &[&str]) -> HashMap<usize, Option<String>> {
    let mut out = HashMap::new();
    let mut open: Vec<(usize, Option<String>)> = Vec::new();
    for (h, line) in lines.iter().enumerate() {
        let Some(level) = crate::headline_level(line) else {
            continue;
        };
        while open.last().is_some_and(|(l, _)| *l >= level) {
            open.pop();
        }
        let own = property_value_opt(lines, h, "CATEGORY");
        let category = own.or_else(|| open.last().and_then(|(_, c)| c.clone()));
        out.insert(h, category.clone());
        open.push((level, category));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::FileFacts;
    use crate::columns::{category_value, item_keyword, item_text};

    const DOC: &str = "#+TODO: NEXT WAIT | DONE GONE\n#+CATEGORY: filecat\n* NEXT [#A] Top :a:\n:PROPERTIES:\n:CATEGORY: top\n:END:\n** WAIT Child\n*** DONE Grandchild\n** GONE Second child\n:PROPERTIES:\n:CATEGORY: second\n:END:\n*** Deep\n* Plain top\n** NEXT Under plain\n* DONE Finished\n";

    #[test]
    fn the_facts_match_the_per_cell_functions_on_every_headline() {
        let lines: Vec<&str> = DOC.split('\n').collect();
        let facts = FileFacts::new(&lines, Some("notes.org"));
        let heads: Vec<usize> = (0..lines.len())
            .filter(|&i| crate::headline_level(lines[i]).is_some())
            .collect();
        assert_eq!(heads.len(), 8);
        for &h in &heads {
            assert_eq!(facts.item_text(h), item_text(&lines, h), "ITEM at {h}");
            assert_eq!(
                facts.item_keyword(h),
                item_keyword(&lines, h),
                "TODO at {h}"
            );
            assert_eq!(
                facts.category(h),
                category_value(&lines, h, Some("notes.org")),
                "CATEGORY at {h}"
            );
        }
    }

    #[test]
    fn categories_inherit_from_the_nearest_ancestor_then_the_file() {
        let lines: Vec<&str> = DOC.split('\n').collect();
        let facts = FileFacts::new(&lines, Some("notes.org"));
        let cat = |line: usize| facts.category(line);
        assert_eq!(cat(2), "top");
        assert_eq!(cat(6), "top", "a child inherits");
        assert_eq!(cat(7), "top", "a grandchild inherits");
        assert_eq!(cat(8), "second", "its own property wins");
        assert_eq!(cat(12), "second");
        assert_eq!(cat(13), "filecat", "a new top level falls back to the file");
        assert_eq!(cat(14), "filecat");
    }

    #[test]
    fn priority_and_blocked_follow_the_files_keywords() {
        let lines: Vec<&str> = DOC.split('\n').collect();
        let facts = FileFacts::new(&lines, None);
        assert_eq!(facts.item_priority(2), "[#A]");
        assert_eq!(facts.item_priority(6), "");
        assert_eq!(facts.blocked(2), "t", "WAIT is not done");
        assert_eq!(facts.blocked(6), "", "its only child is DONE");
        assert_eq!(
            facts.blocked(8),
            "t",
            "Deep has no keyword, so it is not done"
        );
        assert_eq!(facts.blocked(15), "", "no children");
    }
}
