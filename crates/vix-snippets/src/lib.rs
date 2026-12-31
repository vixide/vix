//! JSON snippet files: loading, scope resolution, merging, and the picker's
//! filter state.
//!
//! Snippets are defined in JSON files (the VS Code shape — see
//! `spec/index.md`) gathered from four scopes: bundled, global,
//! media-type, and project. The tabstop syntax in a snippet body is parsed by
//! [`vix_snippet_tool::parse`]; this module handles the files and the merge.
//!
//! Precedence, lowest to highest: bundled (added by the caller), global,
//! media-type (config dir, then project `config/`), project file. [`merge`]
//! lets a later snippet shadow an earlier one **by name**. I/O is lenient on
//! read (missing or malformed files yield no snippets, never an error) and
//! strict on write ([`save_file`] returns `io::Result`). The [`postfix`] module
//! adds expression-wrapping completion (`expr.if`). Spec:
//! `crates/vix-snippets/spec/index.md`.
//!
//! # Examples
//! ```
//! use vix_snippets::{parse_json, Scope};
//! let json = r#"{"Log": {"prefix": "log", "body": ["println!(\"{}\", $1);"]}}"#;
//! let s = parse_json(json, &Scope::Global);
//! assert_eq!(s[0].prefixes, ["log"]);
//! ```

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

pub mod postfix;

use std::path::{Path, PathBuf};

/// Where a snippet came from (used for display and merge precedence).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Built into Vix.
    Bundled,
    /// `<config>/global/snippets/snippets.json`.
    Global,
    /// Snippet files under `<config>/media-types/<type>/<subtype>/snippets/` (and
    /// the project's `config/` equivalent) for the given media type; see
    /// [`media_type_rel`] and [`load_scoped`].
    MediaType(String),
    /// The project's configured snippet file (see [`project_file`]).
    Project,
}

impl Scope {
    /// A short human label for the picker.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Scope::Bundled => "bundled".to_string(),
            Scope::Global => "global".to_string(),
            Scope::MediaType(m) => m.clone(),
            Scope::Project => "project".to_string(),
        }
    }
}

/// One snippet: a name, zero or more expansion prefixes, the body (with tabstop
/// markers), an optional description, and its source scope.
#[derive(Clone, Debug)]
pub struct Snippet {
    /// Display name (the JSON object key).
    pub name: String,
    /// Expansion prefixes (typed + Tab). Empty means picker-only.
    pub prefixes: Vec<String>,
    /// Body text with `$1`/`${1:…}`/`$0` tabstops.
    pub body: String,
    /// Optional human description.
    pub description: String,
    /// Source scope.
    pub scope: Scope,
}

/// Parse a snippet JSON document into snippets tagged with `scope`. Tolerant: a
/// malformed document yields an empty list; entries missing a `body` are skipped.
///
/// `body` and `prefix` may each be a string or an array (body lines are joined
/// with `\n`), as in VS Code snippet files. The result is sorted by name.
#[must_use]
pub fn parse_json(json: &str, scope: &Scope) -> Vec<Snippet> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, val) in map {
        let serde_json::Value::Object(obj) = val else {
            continue;
        };
        let Some(body) = obj.get("body").and_then(json_string_or_lines) else {
            continue;
        };
        let prefixes = obj.get("prefix").map_or_default(json_string_list);
        let description = obj
            .get("description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string();
        out.push(Snippet {
            name,
            prefixes,
            body,
            description,
            scope: scope.clone(),
        });
    }
    // Stable order by name so the picker is deterministic (JSON object order is
    // not guaranteed to be meaningful).
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Serialize `snippets` back to the same JSON shape [`parse_json`] reads:
/// `{"Name": {"prefix": ..., "body": [...], "description": "..."}}` (T205).
/// Bodies are always written as an array of lines; a lone prefix is written as a
/// plain string. `scope`/`name` collisions aren't resolved here — the caller decides
/// whether a later entry overwrites an earlier one before calling this.
#[must_use]
pub fn to_json(snippets: &[Snippet]) -> String {
    let map = snippets
        .iter()
        .map(|s| (s.name.clone(), json_entry(s)))
        .collect();
    // A JSON value's alternate display is its pretty form and cannot fail.
    format!("{:#}", serde_json::Value::Object(map))
}

/// One snippet's value in a snippet file (its name is the key).
fn json_entry(s: &Snippet) -> serde_json::Value {
    let prefix = match s.prefixes.as_slice() {
        [one] => serde_json::Value::String(one.clone()),
        many => serde_json::Value::Array(
            many.iter()
                .cloned()
                .map(serde_json::Value::String)
                .collect(),
        ),
    };
    let body = serde_json::Value::Array(
        s.body
            .split('\n')
            .map(|line| serde_json::Value::String(line.to_string()))
            .collect(),
    );
    let mut entry = serde_json::Map::new();
    entry.insert("prefix".to_string(), prefix);
    entry.insert("body".to_string(), body);
    if !s.description.is_empty() {
        entry.insert(
            "description".to_string(),
            serde_json::Value::String(s.description.clone()),
        );
    }
    serde_json::Value::Object(entry)
}

/// Add `snippet` to the snippet file at `path`, replacing an entry of the same
/// name. Every other entry is kept as written, with the fields Vix does not
/// read. A missing file is created.
///
/// # Errors
///
/// Returns an error, leaving the file as it was, when it cannot be read or is
/// not a JSON object (a comment or a trailing comma makes it so), or when it
/// cannot be written.
pub fn add_to_file(path: &Path, snippet: &Snippet) -> std::io::Result<()> {
    let mut map: serde_json::Map<String, serde_json::Value> = match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => serde_json::Map::new(),
        Ok(text) => serde_json::from_str(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(e) => return Err(e),
    };
    map.insert(snippet.name.clone(), json_entry(snippet));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = format!("{:#}", serde_json::Value::Object(map));
    vix_fileops::write_atomic(path, text.as_bytes())
}

/// A JSON string, or an array of strings joined with newlines.
fn json_string_or_lines(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(a) => Some(
            a.iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

/// A JSON string, or an array of strings, as a `Vec<String>` (empties dropped).
fn json_string_list(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::String(s) if !s.is_empty() => vec![s.clone()],
        serde_json::Value::Array(a) => a
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

/// The built-in snippets ([`vix_snippet_tool::SNIPPETS`]) as [`Snippet`]s with
/// [`Scope::Bundled`]. They have no expansion prefix (picker-only).
#[must_use]
pub fn bundled() -> Vec<Snippet> {
    vix_snippet_tool::SNIPPETS
        .iter()
        .map(|s| Snippet {
            name: s.name.to_string(),
            prefixes: Vec::new(),
            body: s.body.to_string(),
            description: String::new(),
            scope: Scope::Bundled,
        })
        .collect()
}

/// Vix's config directory (e.g. `~/.config/vix/`), or `None` if undeterminable.
/// Derived as the parent of the settings file so snippets live beside it.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    vix_settings::Settings::config_path().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// The global snippets directory, if the config directory is known
/// (`<config>/global/snippets`).
#[must_use]
pub fn global_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("global").join("snippets"))
}

/// The `media-types/<type>/<subtype>/snippets` relative path for `media_type`
/// (e.g. `text/rust` → `media-types/text/rust/snippets`).
#[must_use]
pub fn media_type_rel(media_type: &str) -> PathBuf {
    let mut p = PathBuf::from("media-types");
    for seg in media_type.split('/') {
        p = p.join(seg);
    }
    p.join("snippets")
}

/// The project snippet file path: `root` joined with the relative `project_rel`.
#[must_use]
pub fn project_file(root: &Path, project_rel: &str) -> PathBuf {
    root.join(project_rel)
}

/// Read and parse a single snippet file, returning `[]` if missing/unreadable.
#[must_use]
pub fn load_file(path: &Path, scope: &Scope) -> Vec<Snippet> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_json(&text, scope),
        Err(_) => Vec::new(),
    }
}

/// Write `snippets` to `path` as JSON (T205: New Snippet from Selection),
/// creating the parent directory if it doesn't exist yet — the global
/// snippets directory has no reason to pre-exist before the first save.
///
/// # Errors
///
/// Returns an error if the parent directory can't be created or the file
/// can't be written.
pub fn save_file(path: &Path, snippets: &[Snippet]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    vix_fileops::write_atomic(path, to_json(snippets).as_bytes())
}

/// Load every `*.json` file in `dir` (sorted by name), parsing each with `scope`.
/// A missing directory yields `[]`. Files are read in path order so that when
/// two files define the same name the result is deterministic.
#[must_use]
pub fn load_dir(dir: &Path, scope: &Scope) -> Vec<Snippet> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    files.iter().flat_map(|p| load_file(p, scope)).collect()
}

/// Load and merge file snippets for the active context: the global directory,
/// then the buffer's media-type directories (config + project), then the
/// configured project file. Bundled snippets are added by the caller; later
/// scopes shadow earlier ones by name. All `*.json` files in each snippets
/// directory are loaded.
#[must_use]
pub fn load_scoped(
    media_type: Option<&str>,
    project_root: &Path,
    project_rel: &str,
) -> Vec<Snippet> {
    let mut snippets: Vec<Snippet> = Vec::new();
    if let Some(d) = global_dir() {
        snippets.extend(load_dir(&d, &Scope::Global));
    }
    if let Some(mt) = media_type {
        let rel = media_type_rel(mt);
        let scope = Scope::MediaType(mt.to_string());
        // Config dir: <config>/media-types/<type>/snippets.
        if let Some(cfg) = config_dir() {
            snippets.extend(load_dir(&cfg.join(&rel), &scope));
        }
        // Project: <root>/config/media-types/<type>/snippets.
        snippets.extend(load_dir(&project_root.join("config").join(&rel), &scope));
    }
    snippets.extend(load_file(
        &project_file(project_root, project_rel),
        &Scope::Project,
    ));
    snippets
}

/// Merge `extra` onto `base`, shadowing by name (a later snippet of the same name
/// replaces the earlier one), and return the combined library sorted by name.
#[must_use]
pub fn merge(mut base: Vec<Snippet>, extra: Vec<Snippet>) -> Vec<Snippet> {
    for s in extra {
        if let Some(slot) = base.iter_mut().find(|b| b.name == s.name) {
            *slot = s;
        } else {
            base.push(s);
        }
    }
    base.sort_by(|a, b| a.name.cmp(&b.name));
    base
}

/// Find the first snippet (in library order) whose prefix exactly matches `word`
/// (case-sensitive; this is the Tab-expansion lookup).
#[must_use]
pub fn find_by_prefix<'a>(snippets: &'a [Snippet], word: &str) -> Option<&'a Snippet> {
    snippets
        .iter()
        .find(|s| s.prefixes.iter().any(|p| p == word))
}

/// Filter + selection state for the Snippets picker (indices into a library
/// `&[Snippet]` held by the host).
///
/// The picker never owns the library: every method that needs it takes
/// `&[Snippet]`, so the host can reload snippets without invalidating the state.
/// `selected` and `scroll` index the *filtered* list, not the library.
#[derive(Default)]
pub struct Picker {
    /// Case-insensitive filter over name, prefix, and description.
    pub query: String,
    /// Highlighted row within the filtered list.
    pub selected: usize,
    /// First visible filtered row.
    pub scroll: usize,
}

impl Picker {
    /// A fresh picker with an empty filter.
    #[must_use]
    pub fn new() -> Self {
        Picker::default()
    }

    /// Indices into `library` matching the current query.
    #[must_use]
    pub fn matches(&self, library: &[Snippet]) -> Vec<usize> {
        let q = self.query.to_ascii_lowercase();
        library
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                q.is_empty()
                    || s.name.to_ascii_lowercase().contains(&q)
                    || s.description.to_ascii_lowercase().contains(&q)
                    || s.prefixes
                        .iter()
                        .any(|p| p.to_ascii_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Number of rows matching the current filter.
    #[must_use]
    pub fn len(&self, library: &[Snippet]) -> usize {
        self.matches(library).len()
    }

    /// Append to the filter, resetting the highlight.
    pub fn push(&mut self, c: char) {
        self.query.push(c);
        self.selected = 0;
        self.scroll = 0;
    }

    /// Delete the last filter character, resetting the highlight.
    pub fn backspace(&mut self) {
        self.query.pop();
        self.selected = 0;
        self.scroll = 0;
    }

    /// Move the highlight up `n` rows, clamped at the top.
    pub fn up(&mut self, n: usize) {
        self.selected = vix_list_state::page_up(self.selected, n);
    }

    /// Move the highlight down `n`, clamped to the filtered length.
    pub fn down(&mut self, n: usize, library: &[Snippet]) {
        self.selected = vix_list_state::page_down(self.selected, n, self.len(library));
    }

    /// Select a filtered row directly; returns whether it was real.
    pub fn select_index(&mut self, idx: usize, library: &[Snippet]) -> bool {
        match vix_list_state::select_index(idx, self.len(library)) {
            Some(i) => {
                self.selected = i;
                true
            }
            None => false,
        }
    }

    /// Keep the highlight within a window of `height` rows.
    pub fn ensure_visible(&mut self, height: usize, library: &[Snippet]) {
        self.scroll =
            vix_list_state::ensure_visible(self.selected, self.scroll, height, self.len(library));
    }

    /// The library index of the highlighted row, if any.
    #[must_use]
    pub fn selected_library_index(&self, library: &[Snippet]) -> Option<usize> {
        self.matches(library).get(self.selected).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_string_and_array_fields() {
        let json = r#"{
            "Func": { "prefix": "fn", "body": ["fn ${1:n}() {", "\t$0", "}"], "description": "f" },
            "Print": { "prefix": ["pr", "println"], "body": "println!($0);" },
            "NoBody": { "prefix": "x" }
        }"#;
        let s = parse_json(json, &Scope::Global);
        // NoBody is skipped (no body); the rest parse, sorted by name.
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "Func");
        assert_eq!(s[0].body, "fn ${1:n}() {\n\t$0\n}");
        assert_eq!(s[0].prefixes, vec!["fn"]);
        assert_eq!(s[0].description, "f");
        assert_eq!(s[1].prefixes, vec!["pr", "println"]);
    }

    #[test]
    fn malformed_json_yields_nothing() {
        assert!(parse_json("{ not json", &Scope::Global).is_empty());
        assert!(parse_json("[]", &Scope::Global).is_empty());
    }

    #[test]
    fn media_type_rel_splits_into_path_segments() {
        let rel = media_type_rel("text/rust");
        assert_eq!(rel, std::path::Path::new("media-types/text/rust/snippets"));
        let rel = media_type_rel("application/sql");
        assert_eq!(
            rel,
            std::path::Path::new("media-types/application/sql/snippets")
        );
    }

    #[test]
    fn load_dir_reads_all_json_files() {
        let dir = std::env::temp_dir().join(format!("vix-snip-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("a.json"), r#"{"A": {"body": "1"}}"#).unwrap();
        std::fs::write(dir.join("examples.json"), r#"{"B": {"body": "2"}}"#).unwrap();
        std::fs::write(dir.join("ignore.txt"), "not json").unwrap();
        let snips = load_dir(&dir, &Scope::Project);
        assert_eq!(snips.len(), 2, "both JSON files load, the .txt is ignored");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_shadows_by_name() {
        let base = parse_json(
            r#"{"A": {"body": "1"}, "B": {"body": "2"}}"#,
            &Scope::Global,
        );
        let extra = parse_json(
            r#"{"A": {"body": "override"}, "C": {"body": "3"}}"#,
            &Scope::Project,
        );
        let merged = merge(base, extra);
        assert_eq!(merged.len(), 3);
        let a = merged.iter().find(|s| s.name == "A").unwrap();
        assert_eq!(a.body, "override");
        assert_eq!(a.scope, Scope::Project);
    }

    #[test]
    fn find_by_prefix_matches_any_listed_prefix() {
        let s = parse_json(
            r#"{"P": {"prefix": ["pr", "println"], "body": "x"}}"#,
            &Scope::Global,
        );
        assert!(find_by_prefix(&s, "println").is_some());
        assert!(find_by_prefix(&s, "pr").is_some());
        assert!(find_by_prefix(&s, "nope").is_none());
    }

    #[test]
    fn picker_filters_by_query() {
        let lib = parse_json(
            r#"{"Alpha": {"prefix":"al","body":"x"}, "Beta": {"body":"y","description":"second"}}"#,
            &Scope::Global,
        );
        let mut p = Picker::new();
        assert_eq!(p.len(&lib), 2);
        p.push('a');
        p.push('l');
        assert_eq!(p.len(&lib), 1);
        assert_eq!(
            p.selected_library_index(&lib).map(|i| lib[i].name.clone()),
            Some("Alpha".to_string())
        );
    }

    #[test]
    fn to_json_round_trips_through_parse_json() {
        let original = parse_json(
            r#"{
                "Multi": {"prefix": ["a", "b"], "body": "one\ntwo", "description": "d"},
                "Single": {"prefix": "s", "body": "line"}
            }"#,
            &Scope::Global,
        );
        let json = to_json(&original);
        let mut round_tripped = parse_json(&json, &Scope::Global);
        round_tripped.sort_by(|a, b| a.name.cmp(&b.name));
        let mut expected = original;
        expected.sort_by(|a, b| a.name.cmp(&b.name));
        for (a, b) in expected.iter().zip(round_tripped.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.prefixes, b.prefixes);
            assert_eq!(a.body, b.body);
            assert_eq!(a.description, b.description);
        }
    }

    #[test]
    fn to_json_drops_an_empty_description_rather_than_writing_an_empty_string() {
        let json = to_json(&[Snippet {
            name: "N".to_string(),
            prefixes: vec!["n".to_string()],
            body: "b".to_string(),
            description: String::new(),
            scope: Scope::Global,
        }]);
        assert!(!json.contains("description"));
    }

    fn lib3() -> Vec<Snippet> {
        // Index 0 matches "zz" by name, 1 by description, 2 by prefix.
        parse_json(
            r#"{
                "Azz": {"body": "1"},
                "B": {"body": "2", "description": "has zz"},
                "C": {"prefix": "pzz", "body": "3"}
            }"#,
            &Scope::Global,
        )
    }

    #[test]
    fn scope_labels() {
        assert_eq!(Scope::Bundled.label(), "bundled");
        assert_eq!(Scope::Global.label(), "global");
        assert_eq!(Scope::MediaType("text/rust".into()).label(), "text/rust");
        assert_eq!(Scope::Project.label(), "project");
    }

    #[test]
    fn to_json_writes_the_documented_shape() {
        let json = to_json(&[Snippet {
            name: "N".to_string(),
            prefixes: vec!["n".to_string()],
            body: "a\nb".to_string(),
            description: "d".to_string(),
            scope: Scope::Global,
        }]);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"N": {"prefix": "n", "body": ["a", "b"], "description": "d"}})
        );
        assert_eq!(parse_json(&json, &Scope::Global).len(), 1);
    }

    #[test]
    fn empty_string_prefix_is_dropped() {
        let s = parse_json(r#"{"A": {"prefix": "", "body": "x"}}"#, &Scope::Global);
        assert_eq!(s[0].prefixes, [] as [String; 0]);
    }

    #[test]
    fn bundled_mirrors_the_compiled_in_catalogue() {
        let b = bundled();
        assert_eq!(b.len(), vix_snippet_tool::SNIPPETS.len());
        assert!(!b.is_empty());
        assert_eq!(b[0].name, vix_snippet_tool::SNIPPETS[0].name);
        assert_eq!(b[0].body, vix_snippet_tool::SNIPPETS[0].body);
        assert!(
            b.iter()
                .all(|s| s.scope == Scope::Bundled && s.prefixes.is_empty())
        );
    }

    #[test]
    fn config_and_global_dirs_derive_from_the_settings_path() {
        let expected =
            vix_settings::Settings::config_path().and_then(|p| p.parent().map(Path::to_path_buf));
        assert_eq!(config_dir(), expected);
        assert!(
            config_dir().is_some(),
            "a home directory is available in tests"
        );
        assert_ne!(config_dir(), Some(PathBuf::new()));
        assert_eq!(
            global_dir(),
            expected.map(|d| d.join("global").join("snippets"))
        );
    }

    #[test]
    fn project_file_joins_root_and_relative_path() {
        assert_eq!(
            project_file(Path::new("/r"), ".vix/snippets.json"),
            Path::new("/r/.vix/snippets.json")
        );
    }

    #[test]
    fn save_file_creates_parents_and_writes_loadable_json() {
        let dir = std::env::temp_dir().join(format!("vix-snip-save-{}", std::process::id()));
        let path = dir.join("nested").join("s.json");
        let snips = parse_json(r#"{"A": {"prefix": "a", "body": "x"}}"#, &Scope::Global);
        save_file(&path, &snips).unwrap();
        let back = load_file(&path, &Scope::Project);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "A");
    }

    #[test]
    fn load_scoped_reads_project_media_type_dir_and_project_file() {
        let root = std::env::temp_dir().join(format!("vix-snip-scoped-{}", std::process::id()));
        let mt = root.join("config").join(media_type_rel("text/x-vixtest"));
        std::fs::create_dir_all(&mt).unwrap();
        std::fs::write(mt.join("m.json"), r#"{"VixTestMedia": {"body": "1"}}"#).unwrap();
        std::fs::write(root.join("p.json"), r#"{"VixTestProject": {"body": "2"}}"#).unwrap();
        let s = load_scoped(Some("text/x-vixtest"), &root, "p.json");
        let _ = std::fs::remove_dir_all(&root);
        let media = s
            .iter()
            .find(|s| s.name == "VixTestMedia")
            .expect("media snippet");
        assert_eq!(media.scope, Scope::MediaType("text/x-vixtest".into()));
        let proj = s
            .iter()
            .find(|s| s.name == "VixTestProject")
            .expect("project snippet");
        assert_eq!(proj.scope, Scope::Project);
    }

    #[test]
    fn picker_matches_name_description_or_prefix_alone() {
        let lib = lib3();
        let mut p = Picker::new();
        p.query = "ZZ".into();
        assert_eq!(p.matches(&lib), [0, 1, 2]);
        p.query = "azz".into();
        assert_eq!(p.matches(&lib), [0]);
        p.query = "has".into();
        assert_eq!(p.matches(&lib), [1]);
        p.query = "pz".into();
        assert_eq!(p.matches(&lib), [2]);
        p.query = "nope".into();
        assert_eq!(p.matches(&lib), [] as [usize; 0]);
    }

    #[test]
    fn backspace_shortens_the_query_and_resets_the_highlight() {
        let lib = lib3();
        let mut p = Picker::new();
        p.push('p');
        p.push('q');
        assert_eq!(p.len(&lib), 0);
        p.selected = 2;
        p.scroll = 1;
        p.backspace();
        assert_eq!(p.query, "p");
        assert_eq!((p.selected, p.scroll), (0, 0));
        assert_eq!(p.matches(&lib), [2]);
    }

    #[test]
    fn up_and_down_move_and_clamp() {
        let lib = lib3();
        let mut p = Picker::new();
        p.down(1, &lib);
        assert_eq!(p.selected, 1);
        p.down(10, &lib);
        assert_eq!(p.selected, 2);
        p.up(1);
        assert_eq!(p.selected, 1);
        p.up(10);
        assert_eq!(p.selected, 0);
    }

    #[test]
    fn select_index_accepts_only_filtered_rows() {
        let lib = lib3();
        let mut p = Picker::new();
        assert!(p.select_index(2, &lib));
        assert_eq!(p.selected, 2);
        assert!(!p.select_index(3, &lib));
        assert_eq!(p.selected, 2);
    }

    #[test]
    fn ensure_visible_scrolls_to_the_highlight() {
        let lib = lib3();
        let mut p = Picker::new();
        p.selected = 2;
        p.ensure_visible(1, &lib);
        assert_eq!(p.scroll, 2);
    }

    #[test]
    fn selected_library_index_maps_filtered_row_to_library() {
        let lib = lib3();
        let mut p = Picker::new();
        p.query = "has".into();
        assert_eq!(p.selected_library_index(&lib), Some(1));
        p.query = "nope".into();
        assert_eq!(p.selected_library_index(&lib), None);
    }
}
