//! Markdown note links: find them, resolve them, and rewrite them when notes move (T1044).
//!
//! The pure core behind updating links when a Markdown note is renamed or
//! moved, and the building blocks later note views reuse (backlinks, unlinked
//! mentions, broken links, orphans: T1043, T1045).
//!
//! * [`links`] finds every link of a Markdown text with its byte ranges:
//!   wiki links `[[Name]]`, `[[Name#Heading]]`, `[[Name#^block]]`, `[[Name|label]]`,
//!   embeds `![[Name]]` and inline links `[text](path.md)` (with an optional
//!   `#fragment`). Links inside code spans and fenced code blocks are not
//!   links.
//! * [`Notes`] is a project's Markdown files; [`Notes::resolve`] says which file
//!   a link points at, by Obsidian's rules: a wiki link names a file stem
//!   anywhere in the project (or a path from the project root), compared
//!   without regard to case, the shortest path winning; an inline link is a
//!   path relative to the linking file's folder (or, starting with `/`, to
//!   the project root), percent-decoded.
//! * [`Relink`] computes, for a set of moves, the edits each file needs so
//!   its links keep pointing at the same notes; [`apply_edits`] applies them.
//!
//! Spec: `crates/vix-roam/spec/index.md` ("Markdown links").

use std::ops::Range;
use std::path::{Component, Path, PathBuf};

/// What kind of link a [`Link`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinkKind {
    /// `[[Name]]` and its forms with a heading, block or label.
    Wiki,
    /// `![[Name]]`: a wiki link that embeds its target.
    Embed,
    /// `[text](path.md)` or `![alt](path.md)`.
    Inline,
}

/// One link of a Markdown text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Link {
    /// What kind of link it is.
    pub kind: LinkKind,
    /// The bytes of the whole link, from its first `!` or `[` to its last `]` or `)`.
    pub range: Range<usize>,
    /// The bytes of the target as written, without its fragment and label:
    /// what a rewrite replaces, so the rest of the link is kept.
    pub target: Range<usize>,
    /// The target as it resolves: a wiki link's text trimmed, an inline
    /// link's path percent-decoded.
    pub path: String,
    /// The heading or block reference after `#`, without the `#`.
    pub fragment: Option<String>,
    /// A wiki link's label after `|`, or an inline link's text.
    pub label: Option<String>,
    /// An inline link whose destination is written in angle brackets.
    pub angle: bool,
}

/// One replacement in a text: the bytes of `range` become `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinkEdit {
    /// The bytes replaced (a link's [`Link::target`]).
    pub range: Range<usize>,
    /// The new text.
    pub text: String,
}

/// Whether `path` names a Markdown file (`.md` or `.markdown`, in any case).
#[must_use]
pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// Every link of `text`, in order. Code spans and fenced code blocks
/// (three or more backticks or tildes, indented up to three spaces) hold no links, and a `[`
/// escaped with a backslash starts none. Indented code blocks are not
/// recognized (an indented list item's links are links), and a code span
/// does not continue onto the next line.
#[must_use]
pub fn links(text: &str) -> Vec<Link> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0usize;
    for line in text.split_inclusive('\n') {
        let line_start = start;
        let Some(next) = start.checked_add(line.len()) else {
            break;
        };
        start = next;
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
        scan_line(line, line_start, &mut out);
    }
    out
}

/// The run of `c` starting at byte `i` of `b`: its length.
fn run_len(b: &[u8], i: usize, c: u8) -> usize {
    b.get(i..)
        .map_or(0, |rest| rest.iter().take_while(|&&x| x == c).count())
}

/// `line` without up to three leading spaces, or `None` when it is indented more.
fn unindent(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    (line.len().checked_sub(rest.len())? <= 3).then_some(rest)
}

/// The fence `line` opens: its character and length.
fn opens_fence(line: &str) -> Option<(u8, usize)> {
    let rest = unindent(line)?;
    let c = *rest.as_bytes().first()?;
    if c != b'`' && c != b'~' {
        return None;
    }
    let n = run_len(rest.as_bytes(), 0, c);
    if n < 3 {
        return None;
    }
    // A backtick fence's info string holds no backtick.
    if c == b'`' && rest.get(n..).is_some_and(|info| info.contains('`')) {
        return None;
    }
    Some((c, n))
}

/// Whether `line` closes the fence `open`.
fn closes_fence(line: &str, (c, n): (u8, usize)) -> bool {
    let Some(rest) = unindent(line) else {
        return false;
    };
    let len = run_len(rest.as_bytes(), 0, c);
    len >= n && rest.get(len..).is_some_and(|tail| tail.trim().is_empty())
}

/// The code spans of one line, as byte ranges of the line.
fn code_spans(line: &str) -> Vec<Range<usize>> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        if c != b'`' {
            let Some(n) = i.checked_add(1) else { break };
            i = n;
            continue;
        }
        let run = run_len(b, i, b'`');
        let Some(after) = i.checked_add(run) else {
            break;
        };
        let mut j = after;
        let mut closed = None;
        while let Some(&d) = b.get(j) {
            let step = if d == b'`' { run_len(b, j, b'`') } else { 1 };
            if d == b'`' && step == run {
                closed = j.checked_add(step);
                break;
            }
            let Some(n) = j.checked_add(step) else { break };
            j = n;
        }
        match closed {
            Some(end) => {
                out.push(i..end);
                i = end;
            }
            // An unclosed run is literal backticks.
            None => i = after,
        }
    }
    out
}

/// Push the links of `line` (which starts at byte `base` of the text) to `out`.
fn scan_line(line: &str, base: usize, out: &mut Vec<Link>) {
    let spans = code_spans(line);
    let b = line.as_bytes();
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        if let Some(span) = spans.iter().find(|s| s.contains(&i)) {
            i = span.end;
            continue;
        }
        let found = match c {
            b'\\' => {
                let Some(n) = i.checked_add(2) else { break };
                i = n;
                continue;
            }
            b'[' => link_at(line, i),
            _ => None,
        };
        if let Some((hit, end)) = found.and_then(|l| shift(l, base)) {
            out.push(hit);
            i = end;
        } else {
            let Some(n) = i.checked_add(1) else { break };
            i = n;
        }
    }
}

/// `link` (and the line offset `end` where scanning resumes) moved by `by`
/// bytes, from line to text offsets; `end` stays a line offset.
fn shift((mut link, end): (Link, usize), by: usize) -> Option<(Link, usize)> {
    let mv = |r: &Range<usize>| -> Option<Range<usize>> {
        Some(r.start.checked_add(by)?..r.end.checked_add(by)?)
    };
    link.range = mv(&link.range)?;
    link.target = mv(&link.target)?;
    Some((link, end))
}

/// The link whose `[` is at byte `i` of `line`, with the line offset just past it.
fn link_at(line: &str, i: usize) -> Option<(Link, usize)> {
    let b = line.as_bytes();
    let bang = i
        .checked_sub(1)
        .and_then(|p| b.get(p))
        .is_some_and(|&c| c == b'!');
    let next = i.checked_add(1)?;
    if b.get(next) == Some(&b'[') {
        wiki_at(line, i, bang)
    } else {
        inline_at(line, i, bang)
    }
}

/// The wiki link `[[...]]` at byte `i` (an embed when `bang`).
fn wiki_at(line: &str, i: usize, bang: bool) -> Option<(Link, usize)> {
    let open = i.checked_add(2)?;
    let len = line.get(open..)?.find("]]")?;
    let close = open.checked_add(len)?;
    let inner = line.get(open..close)?;
    if inner.is_empty() || inner.contains('[') || inner.contains('\n') {
        return None;
    }
    // In a table the label's pipe is escaped: `[[Name\|label]]`.
    let (dest, label) = match inner.split_once('|') {
        Some((d, l)) => (d.strip_suffix('\\').unwrap_or(d), Some(l.to_string())),
        None => (inner, None),
    };
    let (target, fragment) = match dest.split_once('#') {
        Some((t, f)) => (t, Some(f.to_string())),
        None => (dest, None),
    };
    let end = close.checked_add(2)?;
    let first = if bang { i.checked_sub(1)? } else { i };
    let found = Link {
        kind: if bang {
            LinkKind::Embed
        } else {
            LinkKind::Wiki
        },
        range: first..end,
        target: open..open.checked_add(target.len())?,
        path: target.trim().to_string(),
        fragment,
        label,
        angle: false,
    };
    Some((found, end))
}

/// The inline link `[text](dest)` at byte `i` (an image when `bang`).
fn inline_at(line: &str, i: usize, bang: bool) -> Option<(Link, usize)> {
    let bytes = line.as_bytes();
    // The text, brackets nested.
    let mut pos = i.checked_add(1)?;
    let mut depth = 0usize;
    loop {
        match *bytes.get(pos)? {
            b'\\' => {
                pos = pos.checked_add(2)?;
                continue;
            }
            b'[' => depth = depth.checked_add(1)?,
            b']' if depth == 0 => break,
            b']' => depth = depth.checked_sub(1)?,
            _ => {}
        }
        pos = pos.checked_add(1)?;
    }
    let label = line.get(i.checked_add(1)?..pos)?.to_string();
    let paren = pos.checked_add(1)?;
    if bytes.get(paren) != Some(&b'(') {
        return None;
    }
    let mut at = skip_blanks(bytes, paren.checked_add(1)?)?;
    let (dest, angle) = if bytes.get(at) == Some(&b'<') {
        let from = at.checked_add(1)?;
        let len = line.get(from..)?.find(['>', '\n'])?;
        let to = from.checked_add(len)?;
        if bytes.get(to) != Some(&b'>') {
            return None;
        }
        at = to.checked_add(1)?;
        (from..to, true)
    } else {
        let from = at;
        let mut parens = 0usize;
        while let Some(&c) = bytes.get(at) {
            match c {
                b' ' | b'\t' | b'\n' | b'\r' => break,
                b'\\' => {
                    at = at.checked_add(2)?;
                    continue;
                }
                b'(' => parens = parens.checked_add(1)?,
                b')' if parens == 0 => break,
                b')' => parens = parens.checked_sub(1)?,
                _ => {}
            }
            at = at.checked_add(1)?;
        }
        (from..at, false)
    };
    at = skip_title(line, skip_blanks(bytes, at)?)?;
    if bytes.get(at) != Some(&b')') {
        return None;
    }
    let end = at.checked_add(1)?;
    let raw = line.get(dest.clone())?;
    let (path, fragment) = match raw.split_once('#') {
        Some((p, f)) => (p, Some(f.to_string())),
        None => (raw, None),
    };
    let first = if bang { i.checked_sub(1)? } else { i };
    let found = Link {
        kind: LinkKind::Inline,
        range: first..end,
        target: dest.start..dest.start.checked_add(path.len())?,
        path: percent_decode(path),
        fragment,
        label: Some(label),
        angle,
    };
    Some((found, end))
}

/// The first byte at or after `i` that is not a space or tab.
fn skip_blanks(b: &[u8], i: usize) -> Option<usize> {
    let n = b.get(i..).map_or(0, |rest| {
        rest.iter()
            .take_while(|&&c| c == b' ' || c == b'\t')
            .count()
    });
    i.checked_add(n)
}

/// Past an optional link title (`"…"`, `'…'` or `(…)`) at byte `i` and the
/// blanks after it; `None` when a title starts but does not end.
fn skip_title(line: &str, i: usize) -> Option<usize> {
    let close = match line.as_bytes().get(i) {
        Some(b'"') => '"',
        Some(b'\'') => '\'',
        Some(b'(') => ')',
        _ => return Some(i),
    };
    let s = i.checked_add(1)?;
    let len = line.get(s..)?.find(close)?;
    let e = s.checked_add(len)?.checked_add(1)?;
    skip_blanks(line.as_bytes(), e)
}

/// `s` with each `%XX` escape decoded; a malformed escape, or bytes that are
/// not UTF-8 once decoded, are kept as written.
#[must_use]
pub fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        let hex = if c == b'%' {
            i.checked_add(1)
                .zip(i.checked_add(3))
                .and_then(|(a, z)| s.get(a..z))
                .filter(|h| h.bytes().all(|d| d.is_ascii_hexdigit()))
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        } else {
            None
        };
        let (byte, step) = hex.map_or((c, 1), |v| (v, 3));
        out.push(byte);
        let Some(n) = i.checked_add(step) else { break };
        i = n;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// `path` as an inline link destination: the characters a bare
/// destination cannot hold, and those that would read as an escape or a
/// fragment, percent-encoded. In angle brackets only `<`, `>` and `%` and `#` are.
#[must_use]
pub fn percent_encode(path: &str, angle: bool) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            ' ' if !angle => out.push_str("%20"),
            '(' if !angle => out.push_str("%28"),
            ')' if !angle => out.push_str("%29"),
            _ => out.push(ch),
        }
    }
    out
}

/// `text` with `edits` applied, or `None` when two overlap or one is not on
/// character boundaries of `text`.
#[must_use]
pub fn apply_edits(text: &str, edits: &[LinkEdit]) -> Option<String> {
    let mut sorted: Vec<&LinkEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| (e.range.start, e.range.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for e in sorted {
        out.push_str(text.get(at..e.range.start)?);
        out.push_str(&e.text);
        at = e.range.end;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}

/// `name` without a `.md` or `.markdown` extension (in any case), and the
/// extension it had (with its dot), if any.
fn split_ext(name: &str) -> (&str, &str) {
    for ext in [".md", ".markdown"] {
        let Some(cut) = name.len().checked_sub(ext.len()) else {
            continue;
        };
        if let (Some(stem), Some(tail)) = (name.get(..cut), name.get(cut..))
            && tail.eq_ignore_ascii_case(ext)
            && !stem.is_empty()
        {
            return (stem, tail);
        }
    }
    (name, "")
}

/// The last component of a `/`-separated relative path.
fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// The folder of a `/`-separated relative path, as its components.
fn folder(rel: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = rel.split('/').collect();
    parts.pop();
    parts
}

/// `parts` with `.` and empty components dropped and each `..` applied;
/// `None` when a `..` would leave the project.
fn normalize<'a>(parts: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for p in parts {
        match p {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            _ => out.push(p),
        }
    }
    Some(out.join("/"))
}

/// The path from the folder `from` to the file `to` (both relative to the
/// project root, `/`-separated).
fn relative(from: &[&str], to: &str) -> String {
    let target: Vec<&str> = to.split('/').collect();
    let common = from.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let ups = from.iter().skip(common).count();
    let mut parts: Vec<&str> = std::iter::repeat_n("..", ups).collect();
    parts.extend(target.iter().skip(common));
    parts.join("/")
}

/// Whether an inline link's path names something outside the project's
/// files: a URL, a mail address or a fragment of the same file.
fn external(path: &str) -> bool {
    path.is_empty() || path.contains("://") || path.starts_with("mailto:") || path.starts_with('#')
}

/// A project's Markdown files, for resolving links.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// The project root.
    root: PathBuf,
    /// Each file relative to the root, components joined with `/`, sorted.
    files: Vec<String>,
    /// The files by name, built with them.
    index: index::NameIndex,
}

impl Notes {
    /// The Markdown files among `files` that are under `root`; others are ignored.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>, files: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut notes = Self {
            root: root.into(),
            files: Vec::new(),
            index: index::NameIndex::default(),
        };
        notes.files = files
            .into_iter()
            .filter(|f| is_markdown(f))
            .filter_map(|f| notes.rel(&f))
            .collect();
        notes.files.sort();
        notes.files.dedup();
        notes.index = index::NameIndex::of(&notes.files);
        notes
    }

    /// The project root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// How many notes there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Every note's path, sorted.
    pub fn files(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.files.iter().map(|r| self.abs(r))
    }

    /// Whether `path` is one of the notes.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.rel(path)
            .is_some_and(|r| self.files.binary_search(&r).is_ok())
    }

    /// `path` relative to the root, `/`-separated; `None` outside it.
    fn rel(&self, path: &Path) -> Option<String> {
        let rest = path.strip_prefix(&self.root).ok()?;
        let mut parts = Vec::new();
        for c in rest.components() {
            match c {
                Component::Normal(s) => parts.push(s.to_str()?),
                Component::CurDir => {}
                _ => return None,
            }
        }
        (!parts.is_empty()).then(|| parts.join("/"))
    }

    /// The absolute path of the relative `rel`.
    fn abs(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        p.extend(rel.split('/'));
        p
    }

    /// The note a wiki link's `target` names, relative: the file whose stem
    /// (or, for a target with a `/`, whose path from the root or its end)
    /// matches without regard to case, the shortest path first.
    fn wiki_rel(&self, target: &str) -> Option<&str> {
        let target = target.trim().trim_start_matches('/');
        if target.is_empty() {
            return None;
        }
        let want = split_ext(target).0.to_lowercase();
        let suffix = format!("/{want}");
        if !want.contains('/') {
            let stem = self
                .index
                .stem(&want)
                .iter()
                .filter_map(|&i| self.files.get(i));
            return stem
                .min_by_key(|f| (f.matches('/').count(), f.len(), f.as_str()))
                .map(String::as_str);
        }
        self.files
            .iter()
            .filter(|f| {
                let name = split_ext(f).0.to_lowercase();
                if want.contains('/') {
                    name == want || name.ends_with(&suffix)
                } else {
                    split_ext(file_name(f)).0.to_lowercase() == want
                }
            })
            .min_by_key(|f| (f.matches('/').count(), f.len(), f.as_str()))
            .map(String::as_str)
    }

    /// How many notes have the stem `stem` (without regard to case).
    fn stem_count(&self, stem: &str) -> usize {
        self.index.stem(&stem.to_lowercase()).len()
    }

    /// The note an inline link's decoded `path` names from the note `from`
    /// (relative): the exact path, else one that differs only in case.
    fn inline_rel(&self, from: &str, path: &str) -> Option<&str> {
        // (A path without an extension needs no check: every note is a Markdown file.)
        if external(path) {
            return None;
        }
        let want = match path.strip_prefix('/') {
            Some(abs) => normalize(abs.split('/'))?,
            None => normalize(folder(from).into_iter().chain(path.split('/')))?,
        };
        let lower = want.to_lowercase();
        let exact = self.files.binary_search(&want).ok();
        exact
            .or_else(|| self.index.lower(&lower))
            .and_then(|i| self.files.get(i))
            .map(String::as_str)
    }

    /// The note `link`, found in the file `from`, points at; `None` for a
    /// broken or external link, one to the same file by fragment only, or a
    /// `from` outside the root.
    #[must_use]
    pub fn resolve(&self, from: &Path, link: &Link) -> Option<PathBuf> {
        let rel = match link.kind {
            LinkKind::Wiki | LinkKind::Embed => self.wiki_rel(&link.path)?,
            LinkKind::Inline => self.inline_rel(&self.rel(from)?, &link.path)?,
        };
        Some(self.abs(rel))
    }
}

/// The edits that keep links pointing at the same notes when some files or folders move.
#[derive(Clone, Debug)]
pub struct Relink<'a> {
    /// The notes before the moves.
    before: &'a Notes,
    /// The notes after them.
    after: Notes,
    /// Each move, relative to the root: a file or a folder, from and to.
    moves: Vec<(String, String)>,
}

impl<'a> Relink<'a> {
    /// The relinking for `moves` (each a file or a folder, from and to) of
    /// the notes `before`. A move from or to outside the root is ignored.
    #[must_use]
    pub fn new(before: &'a Notes, moves: &[(PathBuf, PathBuf)]) -> Self {
        let moves: Vec<(String, String)> = moves
            .iter()
            .filter_map(|(f, t)| Some((before.rel(f)?, before.rel(t)?)))
            .collect();
        let mut after = Notes {
            root: before.root.clone(),
            files: before.files.iter().map(|f| map_rel(&moves, f)).collect(),
            index: index::NameIndex::default(),
        };
        after.files.sort();
        after.files.dedup();
        after.index = index::NameIndex::of(&after.files);
        Self {
            before,
            after,
            moves,
        }
    }

    /// The notes once the moves are done.
    #[must_use]
    pub fn after(&self) -> &Notes {
        &self.after
    }

    /// Where `path` is once the moves are done (itself when it does not
    /// move, or is outside the root).
    #[must_use]
    pub fn moved(&self, path: &Path) -> PathBuf {
        match self.before.rel(path) {
            Some(rel) => self.before.abs(&map_rel(&self.moves, &rel)),
            None => path.to_path_buf(),
        }
    }

    /// The edits the note `file` (its path before the moves), holding
    /// `text`, needs so each link that resolved keeps pointing at the same note.
    /// A link already right after the moves is left alone, so is a broken
    /// one. A wiki link keeps its style: a bare name stays a bare name while
    /// no other note has that stem, else it becomes the path from the root;
    /// an extension written stays written. An inline link's path is
    /// recomputed from the folder the linking note ends up in (from the root
    /// when it started with `/`; a leading `./` is kept). Headings, block
    /// references, labels and titles are never touched.
    #[must_use]
    pub fn edits(&self, file: &Path, text: &str) -> Vec<LinkEdit> {
        let Some(from) = self.before.rel(file) else {
            return Vec::new();
        };
        let to = map_rel(&self.moves, &from);
        let mut out = Vec::new();
        for link in links(text) {
            let new = match link.kind {
                LinkKind::Wiki | LinkKind::Embed => self.wiki_edit(&link),
                LinkKind::Inline => self.inline_edit(&from, &to, &link),
            };
            if let Some(text) = new {
                out.push(LinkEdit {
                    range: link.target,
                    text,
                });
            }
        }
        out
    }

    /// A wiki link's new target, when it needs one.
    fn wiki_edit(&self, link: &Link) -> Option<String> {
        let was = self.before.wiki_rel(&link.path)?;
        let now = map_rel(&self.moves, was);
        if self.after.wiki_rel(&link.path) == Some(now.as_str()) {
            return None;
        }
        let written_ext = !split_ext(&link.path).1.is_empty();
        let (stem, ext) = split_ext(file_name(&now));
        let bare = !link.path.contains('/') && self.after.stem_count(stem) <= 1;
        let name = if bare { stem } else { split_ext(&now).0 };
        Some(if written_ext {
            format!("{name}{ext}")
        } else {
            name.to_string()
        })
    }

    /// An inline link's new destination path, when it needs one.
    fn inline_edit(&self, from: &str, to: &str, link: &Link) -> Option<String> {
        let was = self.before.inline_rel(from, &link.path)?;
        let now = map_rel(&self.moves, was);
        if now == was && to == from {
            return None;
        }
        let path = if link.path.starts_with('/') {
            format!("/{now}")
        } else {
            let rel = relative(&folder(to), &now);
            if link.path.starts_with("./") && !rel.starts_with("../") {
                format!("./{rel}")
            } else {
                rel
            }
        };
        (path != link.path).then(|| percent_encode(&path, link.angle))
    }
}

/// Where the relative path `rel` is after `moves`: the first move of it, or of a folder it is in.
fn map_rel(moves: &[(String, String)], rel: &str) -> String {
    for (from, to) in moves {
        if rel == from {
            return to.clone();
        }
        if let Some(rest) = rel
            .strip_prefix(from.as_str())
            .and_then(|r| r.strip_prefix('/'))
        {
            return format!("{to}/{rest}");
        }
    }
    rel.to_string()
}

mod index;
pub mod notes;

#[cfg(test)]
mod tests;
