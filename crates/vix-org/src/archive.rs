//! Archiving with the context Org records (T1009). Org 9.8.7's
//! `org-archive-subtree` (checked with Emacs golden cases) stamps the
//! archived entry with `ARCHIVE_TIME`, `ARCHIVE_FILE`, `ARCHIVE_OLPATH`,
//! `ARCHIVE_CATEGORY`, `ARCHIVE_TODO` and `ARCHIVE_ITAGS` (its default
//! `org-archive-save-context-info`), leaving out the ones with nothing to say.

use super::{archive_subtree, governing, headline_level, realign_tags, set_property};
use crate::columns::{category_value, item_keyword, item_tags, item_text, parent_headline};
use crate::line_at;

/// [`archive_subtree`], with the archived entry stamped as Org stamps it.
/// `file` is the archived-from file as Org names it, `~` for the home
/// folder (`~/notes/todo.org`); its base name is the category when neither
/// a `CATEGORY` property nor `#+CATEGORY:` gives one. Returns the text that
/// stays and the entry for the archive file; `None` off any subtree.
#[must_use]
pub fn archive_subtree_in(
    text: &str,
    line: usize,
    time: &str,
    file: &str,
) -> Option<(String, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = governing(&lines, line)?;
    let (rest, mut entry) = archive_subtree(text, line, time)?;
    let mut ancestors = Vec::new();
    let mut cur = parent_headline(&lines, h);
    while let Some(p) = cur {
        ancestors.push(p);
        cur = parent_headline(&lines, p);
    }
    ancestors.reverse();
    let olpath: Vec<String> = ancestors.iter().map(|&p| item_text(&lines, p)).collect();
    let mut itags: Vec<String> = Vec::new();
    for &p in &ancestors {
        for tag in item_tags(&lines, p).split(':').filter(|t| !t.is_empty()) {
            if !itags.iter().any(|t| t == tag) {
                itags.push(tag.to_string());
            }
        }
    }
    let todo = item_keyword(&lines, h);
    let stamps = [
        ("ARCHIVE_FILE", file.to_string()),
        ("ARCHIVE_OLPATH", olpath.join("/")),
        ("ARCHIVE_CATEGORY", category_value(&lines, h, Some(file))),
        ("ARCHIVE_TODO", todo),
        ("ARCHIVE_ITAGS", itags.join(" ")),
    ];
    for (name, value) in stamps.iter().filter(|(_, v)| !v.is_empty()) {
        entry = set_property(&entry, 0, name, value)?;
    }
    // Org aligns the tags again only when the entry changed level.
    if headline_level(line_at(&lines, h)) != Some(1) {
        entry = entry
            .split('\n')
            .map(|l| {
                if headline_level(l).is_some() {
                    realign_tags(l)
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    Some((rest, entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-14 Mon 09:00";

    /// A tag two ancestors share is inherited once, in the order it first
    /// appears from the top.
    #[test]
    fn inherited_tags_are_listed_once() {
        let doc = "* A :x:\n** B :y:x:\n*** C\nbody\n";
        let (_, entry) = archive_subtree_in(doc, 2, NOW, "~/t.org").unwrap();
        assert!(entry.contains(":ARCHIVE_ITAGS: x y\n"), "{entry}");
    }

    /// The entries Org 9.8.7 wrote to the archive file in Emacs 31.1 (batch,
    /// clock fixed at 2026-12-14 09:00 UTC).
    #[test]
    fn the_archived_entry_is_stamped_as_org_stamps_it() {
        let (rest, entry) =
            archive_subtree_in("* Top :t1:\nbody\n", 0, NOW, "~/case1.org").unwrap();
        assert_eq!(rest, "");
        assert_eq!(
            entry,
            "* Top :t1:\n:PROPERTIES:\n:ARCHIVE_TIME: 2026-12-14 Mon 09:00\n\
             :ARCHIVE_FILE: ~/case1.org\n:ARCHIVE_CATEGORY: case1\n:END:\nbody\n"
        );
        let doc = "#+CATEGORY: work\n* A :pa:\n** B\n*** [#A] Deep :d:\nx\n";
        let (_, entry) = archive_subtree_in(doc, 3, NOW, "~/case2.org").unwrap();
        assert_eq!(
            entry,
            format!(
                "* [#A] Deep{}:d:\n:PROPERTIES:\n:ARCHIVE_TIME: 2026-12-14 Mon 09:00\n\
                 :ARCHIVE_FILE: ~/case2.org\n:ARCHIVE_OLPATH: A/B\n:ARCHIVE_CATEGORY: work\n\
                 :ARCHIVE_ITAGS: pa\n:END:\nx\n",
                " ".repeat(63)
            )
        );
        let doc = "* A\n:PROPERTIES:\n:CATEGORY: home\n:END:\n** TODO Kid\n";
        let (_, entry) = archive_subtree_in(doc, 4, NOW, "~/case3.org").unwrap();
        assert_eq!(
            entry,
            "* TODO Kid\n:PROPERTIES:\n:ARCHIVE_TIME: 2026-12-14 Mon 09:00\n\
             :ARCHIVE_FILE: ~/case3.org\n:ARCHIVE_OLPATH: A\n:ARCHIVE_CATEGORY: home\n\
             :ARCHIVE_TODO: TODO\n:END:\n"
        );
    }
}
