//! Org-roam node link formatting, bare `[[Title]]` detection, and batch
//! link repair (T1105).
//!
//! Spec: `crates/vix-roam/spec/wiki-link-completion/index.md` and
//! `crates/vix-roam/spec/index.md`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::{headline_stars, node_id, node_link, node_title};

/// One Org-roam node discovered from a project `.org` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgNode {
    /// Workspace-relative file path (forward slashes where possible).
    pub path: String,
    /// The file-level `:ID:` property, when declared.
    pub id: Option<String>,
    /// The trimmed `#+title:` value.
    pub title: String,
}

/// A bare `[[Title]]` link in an `.org` file that names a project node's
/// `#+title:` and no headline in its own file (T1105).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BareTitleLink {
    /// Workspace-relative path of the `.org` file containing the link.
    pub file: String,
    /// 1-based line number of the link.
    pub line: usize,
    /// Byte offset of the opening `[[` in the file.
    pub start: usize,
    /// Byte offset just past the closing `]]` in the file.
    pub end: usize,
    /// The text inside `[[...]]`.
    pub title: String,
    /// Trimmed line text for reporting in [`crate::dead_links`].
    pub line_text: String,
    /// The unambiguous replacement (`[[id:…][Title]]` or `[[file:…][Title]]`),
    /// or `None` when more than one project node shares that title.
    pub replacement: Option<String>,
}

/// Collect every `.org` file carrying a non-empty `#+title:` as an [`OrgNode`].
#[must_use]
pub fn org_nodes(files: &[(String, String)]) -> Vec<OrgNode> {
    files
        .iter()
        .filter_map(|(path, content)| {
            let title = node_title(content)?;
            if title.is_empty() {
                return None;
            }
            let id = node_id(content).filter(|id| !id.is_empty());
            Some(OrgNode {
                path: path.clone(),
                id,
                title,
            })
        })
        .collect()
}

/// Format a working Org link to a node: `[[id:<id>][Title]]` when `id` is
/// present and non-empty, else `[[file:<path>][Title]]` using the node's real
/// path (T1105).
#[must_use]
pub fn node_link_target(id: Option<&str>, path: &str, title: &str) -> String {
    match id.filter(|s| !s.is_empty()) {
        Some(id) => node_link(id, title),
        None => format!("[[file:{path}][{title}]]"),
    }
}

/// The completion insertion text after `[[` for an Org node: `id:<id>][Title`
/// or `file:<path>][Title`, appending `]]` only when `has_closing_brackets` is
/// false so auto-paired brackets are consumed rather than doubled (T1105).
#[must_use]
pub fn org_link_insertion(
    id: Option<&str>,
    path: &str,
    title: &str,
    has_closing_brackets: bool,
) -> String {
    let suffix = if has_closing_brackets { "" } else { "]]" };
    match id.filter(|s| !s.is_empty()) {
        Some(id) => format!("id:{id}][{title}{suffix}"),
        None => format!("file:{path}][{title}{suffix}"),
    }
}

/// Compute a forward-slash relative path from `from_file`'s parent directory to
/// `to_file`, falling back to `to_file` when either has incompatible prefixes.
#[must_use]
pub fn relative_org_path(from_file: &str, to_file: &str) -> String {
    let from_dir = Path::new(from_file)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let from_parts: Vec<&str> = from_dir
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let to_parts: Vec<&str> = Path::new(to_file)
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let common = from_parts
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let ups = from_parts.len().saturating_sub(common);
    let mut parts: Vec<&str> = Vec::with_capacity(ups.saturating_add(to_parts.len()));
    parts.extend(std::iter::repeat_n("..", ups));
    if let Some(rest) = to_parts.get(common..) {
        parts.extend_from_slice(rest);
    }
    if parts.is_empty() {
        to_file.to_string()
    } else {
        parts.join("/")
    }
}

/// Lowercased headline texts declared in `content` (both full trimmed text and
/// without leading `TODO ` / `DONE ` keywords).
fn file_headlines(content: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in content.lines() {
        let Some(stars) = headline_stars(line) else {
            continue;
        };
        let raw = line.get(stars..).unwrap_or("").trim();
        if raw.is_empty() {
            continue;
        }
        let lower = raw.to_lowercase();
        out.insert(lower.clone());
        for kw in ["todo ", "done "] {
            if let Some(rest) = lower.strip_prefix(kw) {
                let stripped = rest.trim();
                if !stripped.is_empty() {
                    out.insert(stripped.to_string());
                }
            }
        }
    }
    out
}

/// Whether `target` already has an explicit Org link scheme or internal target
/// prefix (`id:`, `file:`, `http:`, `https:`, `mailto:`, `#`, `*`).
fn has_explicit_scheme(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("id:")
        || lower.starts_with("file:")
        || lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("mailto:")
        || lower.starts_with('#')
        || lower.starts_with('*')
}

/// Find every bare `[[Title]]` span `(start_in_line, end_in_line, title)` on a
/// single line outside inline `~code~` and `=verbatim=` spans.
fn bare_links_in_line(line: &str) -> Vec<(usize, usize, String)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut code_delim: Option<u8> = None;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if let Some(delim) = code_delim {
            if b == delim {
                code_delim = None;
            }
            i = i.checked_add(1).unwrap_or(bytes.len());
            continue;
        }
        if b == b'~' || b == b'=' {
            // Only enter inline code when a matching delimiter closes on the line.
            if let Some(next) = i.checked_add(1)
                && bytes.get(next..).is_some_and(|rest| rest.contains(&b))
            {
                code_delim = Some(b);
                i = next;
                continue;
            }
        }
        if b == b'[' && bytes.get(i.checked_add(1).unwrap_or(bytes.len())) == Some(&b'[') {
            let content_start = i.checked_add(2).unwrap_or(bytes.len());
            if let Some(rest) = line.get(content_start..)
                && let Some(close_rel) = rest.find("]]")
                && let Some(inner) = rest.get(..close_rel)
                && !inner.contains('[')
                && !inner.contains(']')
            {
                let end = content_start
                    .checked_add(close_rel)
                    .and_then(|p| p.checked_add(2))
                    .unwrap_or(bytes.len());
                let trimmed = inner.trim();
                if !trimmed.is_empty() && !has_explicit_scheme(trimmed) {
                    out.push((i, end, trimmed.to_string()));
                }
                i = end;
                continue;
            }
        }
        i = i.checked_add(1).unwrap_or(bytes.len());
    }
    out
}

/// Find every bare `[[Title]]` link across `files` that names a project node's
/// `#+title:` and matches no headline in its own file (T1105).
#[must_use]
pub fn bare_title_links(files: &[(String, String)]) -> Vec<BareTitleLink> {
    let nodes = org_nodes(files);
    let mut by_title: HashMap<String, Vec<&OrgNode>> = HashMap::new();
    for node in &nodes {
        by_title
            .entry(node.title.to_lowercase())
            .or_default()
            .push(node);
    }
    let mut found = Vec::new();
    for (file, content) in files {
        let headlines = file_headlines(content);
        let mut in_block = false;
        let mut offset = 0usize;
        for (line_idx, raw_line) in content.split_inclusive('\n').enumerate() {
            let line = raw_line.trim_end_matches(['\r', '\n']);
            let trimmed_lc = line.trim_start().to_ascii_lowercase();
            if trimmed_lc.starts_with("#+begin_src") || trimmed_lc.starts_with("#+begin_example") {
                in_block = true;
            } else if trimmed_lc.starts_with("#+end_src") || trimmed_lc.starts_with("#+end_example")
            {
                in_block = false;
            } else if !in_block {
                for (rel_start, rel_end, title) in bare_links_in_line(line) {
                    let key = title.to_lowercase();
                    if headlines.contains(&key) {
                        continue;
                    }
                    let Some(matches) = by_title.get(&key) else {
                        continue;
                    };
                    let replacement = match matches.as_slice() {
                        [only] => {
                            let rel_path = relative_org_path(file, &only.path);
                            Some(node_link_target(only.id.as_deref(), &rel_path, &title))
                        }
                        _ => None,
                    };
                    if let (Some(start), Some(end), Some(line_no)) = (
                        offset.checked_add(rel_start),
                        offset.checked_add(rel_end),
                        line_idx.checked_add(1),
                    ) {
                        found.push(BareTitleLink {
                            file: file.clone(),
                            line: line_no,
                            start,
                            end,
                            title,
                            line_text: line.trim().to_string(),
                            replacement,
                        });
                    }
                }
            }
            offset = offset.checked_add(raw_line.len()).unwrap_or(content.len());
        }
    }
    found
}

/// Compute whole-file rewrites turning every unambiguous bare `[[Title]]` node
/// link in `files` into its working `[[id:…][Title]]` or `[[file:…][Title]]`
/// form, returning `(file, new_content, replacement_count)` for each changed
/// file (T1105).
#[must_use]
pub fn rewrite_bare_title_links(files: &[(String, String)]) -> Vec<(String, String, usize)> {
    let links = bare_title_links(files);
    let mut edits_by_file: HashMap<&str, Vec<(usize, usize, &str)>> = HashMap::new();
    for link in &links {
        if let Some(rep) = link.replacement.as_deref() {
            edits_by_file
                .entry(link.file.as_str())
                .or_default()
                .push((link.start, link.end, rep));
        }
    }
    let mut out = Vec::new();
    for (file, content) in files {
        let Some(mut edits) = edits_by_file.remove(file.as_str()) else {
            continue;
        };
        edits.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut updated = content.clone();
        let mut count = 0usize;
        let mut last_start = updated.len();
        for (start, end, rep) in edits {
            if end <= last_start && updated.is_char_boundary(start) && updated.is_char_boundary(end)
            {
                updated.replace_range(start..end, rep);
                last_start = start;
                count = count.checked_add(1).unwrap_or(count);
            }
        }
        if count > 0 && updated != *content {
            out.push((file.clone(), updated, count));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn org_link_insertion_uses_id_or_real_path_and_avoids_double_brackets() {
        assert_eq!(
            org_link_insertion(Some("ID-1"), "dragon.org", "Dragon", false),
            "id:ID-1][Dragon]]"
        );
        assert_eq!(
            org_link_insertion(Some("ID-1"), "dragon.org", "Dragon", true),
            "id:ID-1][Dragon"
        );
        assert_eq!(
            org_link_insertion(None, "notes/dragon.org", "Dragon", false),
            "file:notes/dragon.org][Dragon]]"
        );
        assert_eq!(
            org_link_insertion(None, "notes/dragon.org", "Dragon", true),
            "file:notes/dragon.org][Dragon"
        );
    }

    #[test]
    fn bare_title_links_finds_broken_node_links_skips_same_file_headlines_and_rewrites() {
        let files = vec![
            (
                "index.org".to_string(),
                ":PROPERTIES:\n:ID: I0\n:END:\n#+title: Index\n* Local\nSee [[Dragon]], [[NoId]], [[Local]], [[Dup]], `[[Dragon]]`, ~[[Dragon]]~.\n#+begin_src org\n[[Dragon]]\n#+end_src\n"
                    .to_string(),
            ),
            (
                "dragon.org".to_string(),
                ":PROPERTIES:\n:ID: D1\n:END:\n#+title: Dragon\n".to_string(),
            ),
            ("sub/no-id.org".to_string(), "#+title: NoId\n".to_string()),
            (
                "dup1.org".to_string(),
                ":PROPERTIES:\n:ID: X1\n:END:\n#+title: Dup\n".to_string(),
            ),
            (
                "dup2.org".to_string(),
                ":PROPERTIES:\n:ID: X2\n:END:\n#+title: Dup\n".to_string(),
            ),
        ];
        let found = bare_title_links(&files);
        let titles: Vec<&str> = found.iter().map(|b| b.title.as_str()).collect();
        // `[[Local]]` is a same-file headline; `~[[Dragon]]~` and src block are skipped.
        assert_eq!(titles, vec!["Dragon", "NoId", "Dup", "Dragon"]);
        assert_eq!(found[0].replacement.as_deref(), Some("[[id:D1][Dragon]]"));
        assert_eq!(
            found[1].replacement.as_deref(),
            Some("[[file:sub/no-id.org][NoId]]")
        );
        assert_eq!(found[2].replacement, None, "duplicate title is ambiguous");

        let rewrites = rewrite_bare_title_links(&files);
        assert_eq!(rewrites.len(), 1);
        assert_eq!(rewrites[0].0, "index.org");
        assert_eq!(rewrites[0].2, 3);
        assert!(
            rewrites[0].1.contains(
                "See [[id:D1][Dragon]], [[file:sub/no-id.org][NoId]], [[Local]], [[Dup]]"
            )
        );
        assert!(rewrites[0].1.contains("~[[Dragon]]~"));
        assert!(
            rewrites[0]
                .1
                .contains("#+begin_src org\n[[Dragon]]\n#+end_src")
        );
    }

    #[test]
    fn dead_links_reports_bare_title_node_links_alongside_dead_ids() {
        let files = vec![
            (
                "a.org".to_string(),
                ":PROPERTIES:\n:ID: A1\n:END:\n#+title: A\nSee [[Dragon]] and [[id:GONE][x]]\n"
                    .to_string(),
            ),
            (
                "dragon.org".to_string(),
                ":PROPERTIES:\n:ID: D1\n:END:\n#+title: Dragon\n".to_string(),
            ),
        ];
        let report = crate::dead_links(&files);
        assert!(report.contains("Dead Links (2)"), "{report}");
        assert!(report.contains(":: id:GONE ::"), "{report}");
        assert!(
            report.contains(":: [[Dragon]] -> [[id:D1][Dragon]] ::"),
            "{report}"
        );
    }
}
