//! What a column view needs from the whole file, worked out once per table
//! (T1018 follow-up): the file's TODO keyword sets (its `#+TODO:` lines) and
//! its category (`#+CATEGORY:` or the file name). Read per cell, both scanned
//! the whole file again for every row, so a 5,000-headline file took seconds.

use super::{
    HashMap, TodoSet, direct_children, file_category, item_tags, keywords, line_at,
    parse_headline_parts, property_value_opt,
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
    /// Each headline's tags and its ancestors', nearest first, in one pass.
    alltags: OnceCell<HashMap<usize, Vec<String>>>,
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
            alltags: OnceCell::new(),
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

    /// The `ALLTAGS` column: the headline's own tags, then each ancestor's,
    /// nearest first, without repeats, colon-wrapped (`""` if none).
    pub(super) fn alltags(&self, h: usize) -> String {
        let all = self.alltags.get_or_init(|| self.all_tags());
        match all.get(&h) {
            Some(tags) if !tags.is_empty() => format!(":{}:", tags.join(":")),
            _ => String::new(),
        }
    }

    /// [`Self::alltags`] for every headline, down the file with a stack of
    /// open ancestors.
    fn all_tags(&self) -> HashMap<usize, Vec<String>> {
        let mut out = HashMap::new();
        let mut open: Vec<(usize, Vec<String>)> = Vec::new();
        for (h, line) in self.lines.iter().enumerate() {
            let Some(level) = crate::headline_level(line) else {
                continue;
            };
            while open.last().is_some_and(|(l, _)| *l >= level) {
                open.pop();
            }
            let mut tags: Vec<String> = Vec::new();
            let own = item_tags(self.lines, h);
            let inherited = open.last().map_or_default(|(_, t)| t.as_slice());
            for t in own
                .trim_matches(':')
                .split(':')
                .map(str::to_string)
                .chain(inherited.iter().cloned())
            {
                if !t.is_empty() && !tags.contains(&t) {
                    tags.push(t);
                }
            }
            out.insert(h, tags.clone());
            open.push((level, tags));
        }
        out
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

/// Write the rolled-up summary values back into `text`: each
/// `(headline line, property, value)` of `pending`, sorted from the last
/// headline up, set in that headline's own entry with
/// [`crate::set_property`]. Each edit touches only the lines from its
/// headline to the next one, so it is made on that entry alone and spliced
/// back, instead of rebuilding the whole file once per headline.
pub(super) fn write_back(text: &str, pending: &[(usize, String, String)]) -> String {
    let mut out: Vec<String> = text.split('\n').map(str::to_string).collect();
    for (h, prop, value) in pending {
        let end = out
            .iter()
            .enumerate()
            .skip(h.saturating_add(1))
            .find(|(_, l)| crate::headline_level(l).is_some())
            .map_or(out.len(), |(i, _)| i);
        let Some(entry) = out.get(*h..end).map(|lines| lines.join("\n")) else {
            continue;
        };
        if let Some(new) = crate::set_property(&entry, 0, prop, value) {
            out.splice(*h..end, new.split('\n').map(str::to_string));
        }
    }
    out.join("\n")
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

    #[test]
    fn write_back_gives_the_same_text_as_one_edit_at_a_time() {
        let doc = "#+COLUMNS: %ITEM %EFFORT{:}\n* Top\n** A\n:PROPERTIES:\n:EFFORT: 1:00\n:END:\n** B\nSCHEDULED: <2026-12-21 Mon>\n:PROPERTIES:\n:EFFORT: 0:30\n:END:\n*** B1\n:PROPERTIES:\n:EFFORT: 0:15\n:END:\n* Second\n** C\n:PROPERTIES:\n:EFFORT: 2:00\n:END:\n";
        let mut pending: Vec<(usize, String, String)> = vec![
            (1, "EFFORT".into(), "1:45".into()),
            (6, "EFFORT".into(), "0:45".into()),
            (15, "EFFORT".into(), "2:00".into()),
            (16, "NEW".into(), "x".into()),
        ];
        pending.sort_by_key(|p| std::cmp::Reverse(p.0));
        let mut naive = doc.to_string();
        for (line, prop, value) in &pending {
            naive = crate::set_property(&naive, *line, prop, value).unwrap_or(naive);
        }
        assert_eq!(super::write_back(doc, &pending), naive);
    }

    #[test]
    fn a_summary_column_is_written_back_into_the_parents_drawer() {
        let doc = "#+COLUMNS: %ITEM %EFFORT{:}\n* Top\n** A\n:PROPERTIES:\n:EFFORT: 1:00\n:END:\n** B\n:PROPERTIES:\n:EFFORT: 0:30\n:END:\n";
        let spec = crate::parse_columns_spec("#+COLUMNS: %ITEM %EFFORT{:}").unwrap();
        let (_, text) = crate::build_column_table(doc, 1, &spec, (2026, 12, 21), None);
        assert!(
            text.starts_with(
                "#+COLUMNS: %ITEM %EFFORT{:}\n* Top\n:PROPERTIES:\n:EFFORT:   1h 30min\n:END:\n** A\n"
            ),
            "{text}"
        );
    }
}
