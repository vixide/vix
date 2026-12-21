//! Markdown note views over a project's notes (T1043, T1045): backlinks
//! with unlinked mentions, "link this mention", following a link (creating
//! the missing note), and the notes health check (broken links, orphans,
//! duplicate titles).
//!
//! These are what Vix adds to a Markdown language server (markdown-oxide by
//! default, else Marksman; T1042), built on the same parsing and resolution
//! as link updates on rename ([`super::links`], [`Notes::resolve`]),
//! and the same split as the Org-roam backlinks compiler
//! ([`crate::backlinks`]): *linked* references (links that resolve
//! to the note) and *unlinked* ones (its title or name in plain text).
//! Everything works without a server.
//!
//! * [`title`] is a note's title: its front matter `title:`, else its
//!   first level-one heading, else its file stem.
//! * [`Scan`] holds the notes' texts and their resolved links;
//!   [`Scan::linked`] and [`Scan::unlinked`] are a note's backlinks,
//!   [`Scan::issues`] the health check, [`Scan::names`] what
//!   [`mention_at`] links a mention to.
//! * [`link_at`], [`fragment_line`], [`new_note_path`] and [`new_note_text`]
//!   follow a link: the line of its heading or `^block`, or the note to
//!   create when it names none.
//!
//! Spec: `crates/vix-roam/spec/index.md` ("Markdown notes").

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use super::{
    Link, LinkEdit, LinkKind, Notes, closes_fence, code_spans, external, file_name, links,
    normalize, opens_fence, split_ext,
};

/// File extensions a wiki link may name that are attachments, not notes:
/// such a link is never reported broken.
const ATTACHMENTS: &[&str] = &[
    "png",
    "jpg",
    "jpeg",
    "gif",
    "svg",
    "webp",
    "bmp",
    "avif",
    "pdf",
    "mp3",
    "mp4",
    "wav",
    "ogg",
    "m4a",
    "webm",
    "mov",
    "canvas",
    "excalidraw",
];

/// The shortest title or file name searched for as an unlinked mention, in
/// characters: shorter ones match too many words.
const MIN_MENTION_CHARS: usize = 3;

/// A place in a note.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Spot {
    /// The note.
    pub file: PathBuf,
    /// The bytes of the place in the note's text.
    pub range: Range<usize>,
    /// Its line, from 1.
    pub line: usize,
    /// How many characters precede it on its line (its column from 0).
    pub col: usize,
    /// The line's text, trimmed.
    pub text: String,
}

impl Spot {
    /// The spot of the bytes `range` of `text`, the text of `file`.
    #[must_use]
    pub fn new(file: &Path, text: &str, range: Range<usize>) -> Self {
        let before = text.get(..range.start).unwrap_or(text);
        let line_start = before
            .rfind('\n')
            .and_then(|i| i.checked_add(1))
            .unwrap_or(0);
        // As many lines as the text before it splits into: one more than
        // its line breaks.
        let line = before.split('\n').count();
        let col = before.get(line_start..).map_or(0, |s| s.chars().count());
        let line_text = text
            .get(line_start..)
            .and_then(|rest| rest.split('\n').next())
            .unwrap_or("")
            .trim()
            .to_string();
        Self {
            file: file.to_path_buf(),
            range,
            line,
            col,
            text: line_text,
        }
    }
}

/// What the health check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum IssueKind {
    /// A wiki or relative Markdown link to a note that does not exist.
    BrokenLink,
    /// A link to a note that exists, with a heading or `^block` it lacks.
    MissingFragment,
    /// A note with no link to another note and none to it.
    Orphan,
    /// A note whose title another note has too (without regard to case).
    DuplicateTitle,
}

/// One finding of the health check.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Issue {
    /// What it is.
    pub kind: IssueKind,
    /// Where: the link, or the start of the note.
    pub spot: Spot,
    /// The link as written, or the note's title.
    pub detail: String,
    /// For a duplicate title, how many notes have it; otherwise 1.
    pub count: usize,
}

/// Each line of `text` that is prose: outside front matter and fenced
/// code, with its byte offset; lines keep their line break.
fn prose_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut front = text.starts_with("---\n") || text.starts_with("---\r\n");
    let mut first = true;
    let mut start = 0usize;
    for line in text.split_inclusive('\n') {
        let at = start;
        let Some(next) = start.checked_add(line.len()) else {
            break;
        };
        start = next;
        if front {
            let t = line.trim_end();
            if !first && (t == "---" || t == "...") {
                front = false;
            }
            first = false;
            continue;
        }
        if let Some(open) = fence {
            if closes_fence(line, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = opens_fence(line) {
            fence = Some(open);
            continue;
        }
        out.push((at, line));
    }
    out
}

/// The front matter's `title:`, unquoted.
fn front_title(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    for line in lines {
        let t = line.trim_end();
        if t == "---" || t == "..." {
            break;
        }
        if let Some(v) = t.strip_prefix("title:") {
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// The ATX headings of `text`: each line's offset, level and text.
fn headings(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for (at, line) in prose_lines(text) {
        let Some(rest) = super::unindent(line) else {
            continue;
        };
        let level = rest.bytes().take_while(|&b| b == b'#').count();
        if !(1..=6).contains(&level) {
            continue;
        }
        let Some(after) = rest.get(level..) else {
            continue;
        };
        if !(after.starts_with(' ') || after.starts_with('\t') || after.trim().is_empty()) {
            continue;
        }
        let body = after.trim();
        // A closing run of #s after a blank is not part of the heading.
        let body = match body.trim_end_matches('#') {
            b if b.ends_with(' ') || b.is_empty() => b.trim_end(),
            _ => body,
        };
        out.push((at, level, body.to_string()));
    }
    out
}

/// A note's title: its front matter `title:`, else its first level-one
/// heading, else the stem of `path`.
#[must_use]
pub fn title(path: &Path, text: &str) -> String {
    front_title(text)
        .or_else(|| {
            headings(text)
                .into_iter()
                .find(|(_, level, body)| *level == 1 && !body.is_empty())
                .map(|(_, _, body)| body)
        })
        .unwrap_or_else(|| stem(path))
}

/// The file stem of `path`, without its Markdown extension.
fn stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    split_ext(&name).0.to_string()
}

/// A heading as an inline link's fragment writes it: lower case, blanks
/// as `-`, punctuation other than `-` and `_` dropped.
fn slug(s: &str) -> String {
    s.trim()
        .chars()
        .filter_map(|c| {
            if c.is_whitespace() {
                Some('-')
            } else if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else {
                None
            }
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The byte offset of the line a link's `fragment` names in `text`: the line
/// ending in (or holding only) `^id` for a block reference `^id`, else the
/// heading whose text or slug matches (of a nested `A#B`, the last part).
fn fragment_offset(text: &str, fragment: &str) -> Option<usize> {
    let fragment = super::percent_decode(fragment.trim());
    if let Some(id) = fragment.strip_prefix('^') {
        if id.is_empty() {
            return None;
        }
        let tail = format!(" ^{id}");
        let alone = format!("^{id}");
        return prose_lines(text)
            .into_iter()
            .find(|(_, l)| {
                let t = l.trim_end();
                t.ends_with(&tail) || t.trim_start() == alone
            })
            .map(|(at, _)| at);
    }
    let want = fragment.rsplit('#').next().unwrap_or(&fragment).trim();
    if want.is_empty() {
        return None;
    }
    let want_slug = slug(want);
    let lower = want.to_lowercase();
    headings(text)
        .into_iter()
        .find(|(_, _, h)| h.to_lowercase() == lower || slug(h) == want_slug)
        .map(|(at, _, _)| at)
}

/// The line (from 1) a link's `fragment` names in `text` (see
/// [`Scan::issues`] for the rules), or `None` when it names none.
#[must_use]
pub fn fragment_line(text: &str, fragment: &str) -> Option<usize> {
    let at = fragment_offset(text, fragment)?;
    Some(text.get(..at)?.split('\n').count())
}

/// The link of `text` whose bytes hold the byte offset `at` (a cursor on
/// its closing bracket counts, one just past it does not).
#[must_use]
pub fn link_at(text: &str, at: usize) -> Option<Link> {
    links(text)
        .into_iter()
        .find(|l| l.range.start <= at && at < l.range.end)
}

/// Whether a wiki link's target names an attachment (an image, a PDF…).
fn is_attachment(path: &str) -> bool {
    let name = file_name(path);
    name.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty() && ATTACHMENTS.iter().any(|a| a.eq_ignore_ascii_case(ext))
    })
}

/// Whether `link` is meant to name a note: a wiki link or embed with a
/// target that is no attachment, or an inline link to a Markdown path that
/// is no URL.
fn names_note(link: &Link) -> bool {
    match link.kind {
        LinkKind::Wiki | LinkKind::Embed => {
            !link.path.trim().is_empty() && !is_attachment(&link.path)
        }
        _ => !external(&link.path) && !split_ext(file_name(&link.path)).1.is_empty(),
    }
}

/// Whether `link` points into its own note by fragment only: `[[#Heading]]`
/// or `[text](#heading)`.
fn same_note(link: &Link) -> bool {
    link.path.trim().is_empty()
        && link
            .fragment
            .as_deref()
            .is_some_and(|f| !f.trim().is_empty())
}

/// Where the note a link names should be created when it does not exist:
/// for a wiki link, its target from the project root (`.md` added when no
/// Markdown extension is written); for an inline link, its path from the
/// linking note's folder (or the root, starting with `/`). `None` when the
/// link resolves, names no note, or would leave the root.
#[must_use]
pub fn new_note_path(notes: &Notes, from: &Path, link: &Link) -> Option<PathBuf> {
    if !names_note(link) || notes.resolve(from, link).is_some() {
        return None;
    }
    let rel = if link.kind == LinkKind::Inline {
        if let Some(abs) = link.path.strip_prefix('/') {
            normalize(abs.split('/'))?
        } else {
            let from_rel = notes.rel(from)?;
            normalize(
                super::folder(&from_rel)
                    .into_iter()
                    .chain(link.path.split('/')),
            )?
        }
    } else {
        let target = link.path.trim().trim_start_matches('/');
        let rel = normalize(target.split('/'))?;
        if split_ext(file_name(&rel)).1.is_empty() {
            format!("{rel}.md")
        } else {
            rel
        }
    };
    (!rel.is_empty()).then(|| notes.abs(&rel))
}

/// The text of a note created at `path` by following a link to it: a
/// level-one heading naming it (its file stem).
#[must_use]
pub fn new_note_text(path: &Path) -> String {
    format!("# {}\n", stem(path).trim())
}

/// The byte ranges in `line` where `name` stands as a word, without regard
/// to case.
fn word_hits(line: &str, name: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let lower = name.to_lowercase();
    let ascii = name.is_ascii();
    let mut skip_to = 0usize;
    for (i, _) in line.char_indices() {
        if i < skip_to {
            continue;
        }
        let Some(end) = i.checked_add(name.len()) else {
            break;
        };
        let Some(s) = line.get(i..end) else {
            continue;
        };
        let same = if ascii {
            s.eq_ignore_ascii_case(name)
        } else {
            s.to_lowercase() == lower
        };
        if !same {
            continue;
        }
        let before = line
            .get(..i)
            .and_then(|p| p.chars().next_back())
            .is_none_or(|c| !c.is_alphanumeric());
        let after = line
            .get(end..)
            .and_then(|p| p.chars().next())
            .is_none_or(|c| !c.is_alphanumeric());
        if before && after {
            out.push(i..end);
            skip_to = end;
        }
    }
    out
}

/// The mentions of any of `names` in `text`: whole words, without regard to
/// case, in prose (not in front matter, fenced code, code spans or links).
/// Where two overlap the longer one wins.
fn mentions(text: &str, names: &[String]) -> Vec<Range<usize>> {
    let link_ranges: Vec<Range<usize>> = links(text).into_iter().map(|l| l.range).collect();
    let mut out: Vec<Range<usize>> = Vec::new();
    for (at, line) in prose_lines(text) {
        let spans = code_spans(line);
        let mut found: Vec<Range<usize>> = Vec::new();
        for name in names {
            for r in word_hits(line, name) {
                if spans.iter().any(|s| s.start < r.end && r.start < s.end) {
                    continue;
                }
                let (Some(s), Some(e)) = (r.start.checked_add(at), r.end.checked_add(at)) else {
                    continue;
                };
                if link_ranges.iter().any(|l| l.start < e && s < l.end) {
                    continue;
                }
                found.push(s..e);
            }
        }
        found.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
        for r in found {
            if out.last().is_none_or(|p| p.end <= r.start) {
                out.push(r);
            }
        }
    }
    out
}

/// The edit that turns the mention under the byte offset `at` of `text` into
/// a wiki link: `names` pairs each name searched for (a title or file
/// name) with the target its link writes (see [`Scan::names`]). The link is
/// `[[target]]` when the mention is written as the target, else
/// `[[target|mention]]`. A cursor just past the mention counts.
#[must_use]
pub fn mention_at(text: &str, at: usize, names: &[(String, String)]) -> Option<LinkEdit> {
    let words: Vec<String> = names.iter().map(|(n, _)| n.clone()).collect();
    let hit = mentions(text, &words)
        .into_iter()
        .find(|r| r.start <= at && at <= r.end)?;
    let written = text.get(hit.clone())?;
    let lower = written.to_lowercase();
    let (_, target) = names
        .iter()
        .filter(|(n, _)| n.to_lowercase() == lower)
        .min_by_key(|(n, _)| usize::from(n != written))?;
    let text = if written == target {
        format!("[[{target}]]")
    } else {
        format!("[[{target}|{written}]]")
    };
    Some(LinkEdit { range: hit, text })
}

/// One scanned note.
#[derive(Clone, Debug)]
struct Scanned {
    /// Its path.
    path: PathBuf,
    /// Its text.
    text: String,
    /// Its title.
    title: String,
    /// Each link with the note it resolves to.
    links: Vec<(Link, Option<PathBuf>)>,
}

/// A project's notes with their texts and resolved links: the one scan the
/// backlinks, unlinked mentions and the health check read.
#[derive(Clone, Debug)]
pub struct Scan<'a> {
    /// The notes.
    notes: &'a Notes,
    /// The notes read, in path order.
    files: Vec<Scanned>,
}

impl<'a> Scan<'a> {
    /// The scan of `texts` (each a note's path and text); a path that is
    /// not one of `notes` is ignored. A note without a text still resolves
    /// links but is not read.
    #[must_use]
    pub fn new(notes: &'a Notes, texts: impl IntoIterator<Item = (PathBuf, String)>) -> Self {
        let mut files: Vec<Scanned> = texts
            .into_iter()
            .filter(|(p, _)| notes.contains(p))
            .map(|(path, text)| {
                let links = links(&text)
                    .into_iter()
                    .map(|l| {
                        let to = notes.resolve(&path, &l);
                        (l, to)
                    })
                    .collect();
                Scanned {
                    title: title(&path, &text),
                    path,
                    text,
                    links,
                }
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.dedup_by(|a, b| a.path == b.path);
        Self { notes, files }
    }

    /// The notes scanned.
    #[must_use]
    pub fn notes(&self) -> &Notes {
        self.notes
    }

    /// The scanned note at `path`.
    fn file(&self, path: &Path) -> Option<&Scanned> {
        let at = self
            .files
            .binary_search_by(|f| f.path.as_path().cmp(path))
            .ok()?;
        self.files.get(at)
    }

    /// The title of the note at `path`, when it was read.
    #[must_use]
    pub fn title(&self, path: &Path) -> Option<&str> {
        self.file(path).map(|f| f.title.as_str())
    }

    /// The text of the note at `path`, when it was read.
    #[must_use]
    pub fn text(&self, path: &Path) -> Option<&str> {
        self.file(path).map(|f| f.text.as_str())
    }

    /// The *linked* references to `target`: every link in another note
    /// that resolves to it, in path order.
    #[must_use]
    pub fn linked(&self, target: &Path) -> Vec<Spot> {
        self.files
            .iter()
            .filter(|f| f.path != target)
            .flat_map(|f| {
                f.links
                    .iter()
                    .filter(|(_, to)| to.as_deref() == Some(target))
                    .map(|(l, _)| Spot::new(&f.path, &f.text, l.range.clone()))
            })
            .collect()
    }

    /// The names a mention of `target` is searched for by: its title and
    /// its file stem, those shorter than three characters left out.
    fn mention_names(&self, target: &Path) -> Vec<String> {
        let mut names = vec![stem(target)];
        if let Some(t) = self.title(target) {
            names.push(t.to_string());
        }
        names.retain(|n| n.trim().chars().count() >= MIN_MENTION_CHARS);
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
        names
    }

    /// The *unlinked* references to `target`: in every other note, its
    /// title or file stem written as a whole word (without regard to case)
    /// in prose, outside links and code.
    #[must_use]
    pub fn unlinked(&self, target: &Path) -> Vec<Spot> {
        let names = self.mention_names(target);
        if names.is_empty() {
            return Vec::new();
        }
        self.files
            .iter()
            .filter(|f| f.path != target)
            .flat_map(|f| {
                mentions(&f.text, &names)
                    .into_iter()
                    .map(|r| Spot::new(&f.path, &f.text, r))
            })
            .collect()
    }

    /// The wiki link target that names `path`: its stem when no other note
    /// has that stem, else its path from the root without extension.
    fn wiki_target(&self, path: &Path) -> Option<String> {
        let rel = self.notes.rel(path)?;
        let stem = split_ext(file_name(&rel)).0;
        Some(if self.notes.stem_count(stem) <= 1 {
            stem.to_string()
        } else {
            split_ext(&rel).0.to_string()
        })
    }

    /// Every name a mention may be linked by, with the wiki link target it
    /// writes: each read note's title and file stem (three characters or
    /// more), for [`mention_at`].
    #[must_use]
    pub fn names(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for f in &self.files {
            let Some(target) = self.wiki_target(&f.path) else {
                continue;
            };
            for name in self.mention_names(&f.path) {
                out.push((name, target.clone()));
            }
        }
        out
    }

    /// The broken links and missing fragments of one note.
    fn link_issues(&self, f: &Scanned, out: &mut Vec<Issue>) {
        for (link, to) in &f.links {
            let written = f.text.get(link.range.clone()).unwrap_or("").to_string();
            let spot = || Spot::new(&f.path, &f.text, link.range.clone());
            let kind = if same_note(link) {
                let frag = link.fragment.as_deref().unwrap_or("");
                fragment_offset(&f.text, frag)
                    .is_none()
                    .then_some(IssueKind::MissingFragment)
            } else if let Some(target) = to {
                match (link.fragment.as_deref(), self.text(target)) {
                    (Some(frag), Some(text)) if !frag.trim().is_empty() => {
                        fragment_offset(text, frag)
                            .is_none()
                            .then_some(IssueKind::MissingFragment)
                    }
                    _ => None,
                }
            } else {
                names_note(link).then_some(IssueKind::BrokenLink)
            };
            if let Some(kind) = kind {
                out.push(Issue {
                    kind,
                    spot: spot(),
                    detail: written,
                    count: 1,
                });
            }
        }
    }

    /// The notes health check: broken wiki and relative links (to a note
    /// that does not exist), links to a heading or `^block` the target lacks
    /// (and `[[#Heading]]` in the same note), orphan notes (no link to
    /// another note, none from one) and notes sharing a title (without regard
    /// to case). Links to attachments, URLs and links inside code are not
    /// checked. In that order, each by path and place.
    #[must_use]
    pub fn issues(&self) -> Vec<Issue> {
        let mut out = Vec::new();
        for f in &self.files {
            self.link_issues(f, &mut out);
        }
        // Every note another note links to, gathered once.
        let linked_in: std::collections::HashSet<&Path> = self
            .files
            .iter()
            .flat_map(|g| {
                g.links
                    .iter()
                    .filter_map(move |(_, to)| to.as_deref().filter(|t| *t != g.path))
            })
            .collect();
        for f in &self.files {
            let links_out = f
                .links
                .iter()
                .any(|(_, to)| to.as_ref().is_some_and(|t| *t != f.path));
            let links_in = linked_in.contains(f.path.as_path());
            if !links_out && !links_in {
                out.push(Issue {
                    kind: IssueKind::Orphan,
                    spot: Spot::new(&f.path, &f.text, 0..0),
                    detail: f.title.clone(),
                    count: 1,
                });
            }
        }
        let mut by_title: BTreeMap<String, Vec<&Scanned>> = BTreeMap::new();
        for f in &self.files {
            by_title.entry(f.title.to_lowercase()).or_default().push(f);
        }
        for group in by_title.values().filter(|g| g.len() > 1) {
            for f in group {
                out.push(Issue {
                    kind: IssueKind::DuplicateTitle,
                    spot: Spot::new(&f.path, &f.text, 0..0),
                    detail: f.title.clone(),
                    count: group.len(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.kind, &a.spot.file, a.spot.range.start).cmp(&(
                b.kind,
                &b.spot.file,
                b.spot.range.start,
            ))
        });
        out
    }
}

#[cfg(test)]
mod tests;
