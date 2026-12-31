//! Minimal [EditorConfig](https://editorconfig.org/) support: resolve the indent
//! and on-save normalization properties that apply to a file. Vim modelines and
//! Emacs file variables, the settings a file states in itself, are in
//! [`modeline`].
//!
//! This is a focused, dependency-free reader (it reuses the crate's `regex`). It
//! walks up from the file's directory collecting `.editorconfig` files, stopping
//! at one whose preamble sets `root = true`, parses the INI-style sections, and
//! matches their glob patterns against the file. Properties from `.editorconfig`
//! files nearer the file win; within a file, a later matching section wins.
//!
//! Recognized properties: `indent_style`, `indent_size`, `tab_width`,
//! `trim_trailing_whitespace`, `insert_final_newline`, `end_of_line`
//! ([`end_of_line`]). The glob matcher supports
//! the common forms (`*`, `**`, `?`, `[...]`, `{a,b}`, `{s1,s2}` extension lists);
//! exotic patterns (`{num1..num2}`) are not handled.
//!
//! `.editorconfig` files are read through the active `vix_authority` slot (T710)
//! so remote workspaces resolve their config on the remote side. Malformed lines,
//! unknown keys and unparsable values are skipped silently, never an error: a
//! broken config must not stop a file from opening. Spec:
//! `crates/vix-editorconfig/spec/index.md`.
//!
//! # Examples
//! ```
//! use vix_editorconfig::Resolved;
//! let r = Resolved { indent_is_tab: Some(false), indent_size: Some(2), ..Resolved::default() };
//! assert_eq!(r.indent_string().as_deref(), Some("  "));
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

use std::path::Path;

pub mod modeline;

/// Largest `indent_size` or `tab_width` that applies, as for a modeline.
const MAX_WIDTH: usize = modeline::MAX_WIDTH;

/// The largest `.editorconfig` read; a larger one is skipped.
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// The `EditorConfig` properties that apply to a file, each `None` when unset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    /// `Some(true)` for `indent_style = tab`, `Some(false)` for `space`.
    pub indent_is_tab: Option<bool>,
    /// `indent_size` as a number (`indent_size = tab` is recorded as `None` here
    /// and falls back to `tab_width`).
    pub indent_size: Option<usize>,
    /// `tab_width`.
    pub tab_width: Option<usize>,
    /// `trim_trailing_whitespace`.
    pub trim_trailing_whitespace: Option<bool>,
    /// `insert_final_newline`.
    pub insert_final_newline: Option<bool>,
}

impl Resolved {
    /// The indent string Tab should insert per this config, if it specifies one:
    /// a tab for `indent_style = tab`, else `indent_size`/`tab_width` spaces.
    ///
    /// Returns `None` when `indent_style` is unset, even if a size is known: the
    /// style decides whether the config speaks about indentation at all. The size
    /// falls back to 4 and is clamped to 1–16.
    #[must_use]
    pub fn indent_string(&self) -> Option<String> {
        if self.indent_is_tab? {
            Some("\t".to_string())
        } else {
            let n = self.indent_size.or(self.tab_width).unwrap_or(4);
            Some(" ".repeat(n.clamp(1, MAX_WIDTH)))
        }
    }
}

/// Resolve the `EditorConfig` properties for `path` by reading `.editorconfig`
/// files from its directory upward. Returns an all-`None` [`Resolved`] when there
/// are no applicable files.
#[must_use]
pub fn resolve(path: &Path) -> Resolved {
    let mut out = Resolved::default();
    for_each_property(path, |key, value| apply_kv(&mut out, key, value));
    out
}

/// The line break `end_of_line` asks for in `path` (`"\n"`, `"\r\n"` or
/// `"\r"`), resolved as [`resolve`] resolves the other properties; `None`
/// when no file sets it, or sets something else (T1123).
///
/// It is a function of its own, not a field of [`Resolved`], so adding it
/// breaks no code that builds one.
#[must_use]
pub fn end_of_line(path: &Path) -> Option<&'static str> {
    let mut out = None;
    for_each_property(path, |key, value| {
        if key == "end_of_line" {
            match value.to_ascii_lowercase().as_str() {
                "lf" => out = Some("\n"),
                "crlf" => out = Some("\r\n"),
                "cr" => out = Some("\r"),
                "unset" => out = None,
                _ => {}
            }
        }
    });
    out
}

/// Call `apply` with every property that applies to `path`, a later call
/// overriding an earlier one.
fn for_each_property(path: &Path, mut apply: impl FnMut(&str, &str)) {
    // (directory, file text) pairs, nearest directory first as discovered.
    let mut chain: Vec<(std::path::PathBuf, String)> = Vec::new();
    let mut dir = path.parent();
    // The workspace's files, so through the authority slot (T710).
    let auth = vix_authority::current();
    while let Some(d) = dir {
        // Guarded, since opening any file reads this: a pipe, a device or a
        // huge file is skipped like one that is not there.
        if let Ok(file) = auth.read_text_guarded(&d.join(".editorconfig"), MAX_FILE_BYTES) {
            let text = file.text;
            let is_root = preamble_is_root(&text);
            chain.push((d.to_path_buf(), text));
            if is_root {
                break;
            }
        }
        dir = d.parent();
    }
    // Farthest first so nearer files override.
    for (base, text) in chain.iter().rev() {
        apply_file(&mut apply, base, text, path);
    }
}

/// Whether the preamble (lines before the first `[section]`) sets `root = true`.
fn preamble_is_root(text: &str) -> bool {
    for line in text.lines() {
        let line = strip_comment(line).trim();
        if line.starts_with('[') {
            break;
        }
        if let Some((k, v)) = split_kv(line)
            && k.eq_ignore_ascii_case("root")
        {
            return v.eq_ignore_ascii_case("true");
        }
    }
    false
}

/// Apply every matching section of one `.editorconfig` (`text`, located at `base`),
/// in file order so later sections win.
fn apply_file(apply: &mut impl FnMut(&str, &str), base: &Path, text: &str, path: &Path) {
    let rel = path.strip_prefix(base).unwrap_or(path);
    let rel = rel.to_string_lossy().replace('\\', "/");
    let mut matching = false;
    for line in text.lines() {
        let line = strip_comment(line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(pat) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            // A section header resets matching; keys before any header (the
            // preamble) never apply because `matching` starts false.
            matching = glob_matches(pat, &rel);
            continue;
        }
        if !matching {
            continue;
        }
        if let Some((k, v)) = split_kv(line) {
            apply(&k.to_ascii_lowercase(), v.trim());
        }
    }
}

/// Apply one `key = value` pair to `out`.
fn apply_kv(out: &mut Resolved, key: &str, value: &str) {
    match key {
        "indent_style" => match value.to_ascii_lowercase().as_str() {
            "tab" => out.indent_is_tab = Some(true),
            "space" => out.indent_is_tab = Some(false),
            _ => {}
        },
        "indent_size" => {
            if let Some(n) = parse_width(value) {
                out.indent_size = Some(n);
            }
        }
        "tab_width" => {
            if let Some(n) = parse_width(value) {
                out.tab_width = Some(n);
            }
        }
        "trim_trailing_whitespace" => out.trim_trailing_whitespace = parse_bool(value),
        "insert_final_newline" => out.insert_final_newline = parse_bool(value),
        _ => {}
    }
}

/// Parse a width, 1 to [`MAX_WIDTH`]; anything else (`tab` included) is
/// ignored.
fn parse_width(value: &str) -> Option<usize> {
    value.parse().ok().filter(|n| (1..=MAX_WIDTH).contains(n))
}

/// Parse an `EditorConfig` boolean (`true`/`false`, case-insensitive).
fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Strip a trailing `;`/`#` comment from a line (`EditorConfig` comments).
fn strip_comment(line: &str) -> &str {
    line.split_once(['#', ';']).map_or(line, |(head, _)| head)
}

/// Split a `key = value` line, trimming both sides.
fn split_kv(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once('=')?;
    Some((k.trim(), v.trim()))
}

/// Whether `EditorConfig` glob `pat` matches the file path `rel` (relative to the
/// `.editorconfig` directory, with `/` separators). A pattern without a `/`
/// matches the file name in any directory.
fn glob_matches(pat: &str, rel: &str) -> bool {
    let anchored = pat.contains('/');
    let subject = if anchored {
        rel.to_string()
    } else {
        rel.rsplit('/').next().unwrap_or(rel).to_string()
    };
    // An invalid translated pattern just fails to compile and matches nothing.
    let re = format!("^{}$", glob_to_regex(pat));
    regex::Regex::new(&re).is_ok_and(|r| r.is_match(&subject))
}

/// Translate an `EditorConfig` glob into a regex body.
///
/// Scans with a `Chars` iterator and slices of its remaining text rather than
/// index arithmetic, so every step provably consumes input.
fn glob_to_regex(pat: &str) -> String {
    let mut out = String::new();
    let mut rest = pat.chars();
    while let Some(c) = rest.next() {
        match c {
            '*' => {
                if let Some(after) = rest.as_str().strip_prefix('*') {
                    out.push_str(".*");
                    rest = after.chars();
                } else {
                    out.push_str("[^/]*");
                }
            }
            '?' => out.push_str("[^/]"),
            '{' => {
                // Brace alternation: {a,b,c} -> (a|b|c). An unclosed brace is
                // a literal `{` and scanning resumes right after it.
                if let Some((inner, after)) = rest.as_str().split_once('}') {
                    let alts: Vec<String> = inner.split(',').map(regex_escape).collect();
                    out.push('(');
                    out.push_str(&alts.join("|"));
                    out.push(')');
                    rest = after.chars();
                } else {
                    out.push_str("\\{");
                }
            }
            '[' => {
                // Character class: pass through, mapping a leading ! to ^. An
                // unclosed class runs to the end of the pattern.
                out.push('[');
                let mut class = rest.as_str();
                if let Some(negated) = class.strip_prefix('!') {
                    out.push('^');
                    class = negated;
                }
                let (body, after) = class.split_once(']').unwrap_or((class, ""));
                out.push_str(body);
                out.push(']');
                rest = after.chars();
            }
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Escape regex metacharacters in a literal brace alternative.
fn regex_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if ".+*?()|[]{}^$\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_star_matches_extension() {
        assert!(glob_matches("*.rs", "src/main.rs"));
        assert!(!glob_matches("*.rs", "src/main.py"));
    }

    #[test]
    fn glob_brace_extension_list() {
        assert!(glob_matches("*.{js,ts}", "a/b.ts"));
        assert!(glob_matches("*.{js,ts}", "a/b.js"));
        assert!(!glob_matches("*.{js,ts}", "a/b.rs"));
    }

    #[test]
    fn glob_doublestar_crosses_directories() {
        assert!(glob_matches("**/*.rs", "deep/nested/x.rs"));
        assert!(glob_matches("*", "anything"));
    }

    #[test]
    fn resolved_indent_string() {
        let tab = Resolved {
            indent_is_tab: Some(true),
            ..Default::default()
        };
        assert_eq!(tab.indent_string(), Some("\t".to_string()));
        let spaces = Resolved {
            indent_is_tab: Some(false),
            indent_size: Some(2),
            ..Default::default()
        };
        assert_eq!(spaces.indent_string(), Some("  ".to_string()));
        assert_eq!(Resolved::default().indent_string(), None);
    }

    #[test]
    fn glob_to_regex_translates_each_form() {
        assert_eq!(glob_to_regex(""), "");
        assert_eq!(glob_to_regex("*.rs"), r"[^/]*\.rs");
        assert_eq!(glob_to_regex("**/x"), ".*/x");
        assert_eq!(glob_to_regex("a**"), "a.*");
        assert_eq!(glob_to_regex("a?c"), "a[^/]c");
        assert_eq!(glob_to_regex("{a,b.c}d"), r"(a|b\.c)d");
        assert_eq!(glob_to_regex("x{ab"), r"x\{ab");
        assert_eq!(glob_to_regex("[!ab]x"), "[^ab]x");
        assert_eq!(glob_to_regex("[a]b"), "[a]b");
        assert_eq!(glob_to_regex("[ab"), "[ab]");
        assert_eq!(glob_to_regex("[!"), "[^]");
        assert_eq!(glob_to_regex(r"a+b(c)|^$\"), r"a\+b\(c\)\|\^\$\\");
    }

    #[test]
    fn glob_single_star_and_question_stay_in_one_segment() {
        assert!(glob_matches("src/*.rs", "src/main.rs"));
        assert!(!glob_matches("src/*.rs", "src/a/main.rs"));
        assert!(glob_matches("src/**.rs", "src/a/main.rs"));
        assert!(glob_matches("a?c", "abc"));
        assert!(!glob_matches("a?c", "ac"));
        assert!(!glob_matches("x/a?c", "x/a/c"));
    }

    #[test]
    fn glob_character_classes() {
        assert!(glob_matches("[ab].txt", "a.txt"));
        assert!(!glob_matches("[ab].txt", "c.txt"));
        assert!(glob_matches("[!ab].txt", "c.txt"));
        assert!(!glob_matches("[!ab].txt", "a.txt"));
    }

    #[test]
    fn glob_escapes_regex_metacharacters() {
        assert!(glob_matches("a+b.(c)", "a+b.(c)"));
        assert!(!glob_matches("a+b.(c)", "aab.c"));
        assert!(!glob_matches("main.rs", "mainxrs"));
        assert!(glob_matches("x{y", "x{y"));
    }

    #[test]
    fn preamble_root_true_is_detected() {
        assert!(preamble_is_root("root = true\n[*]\n"));
        assert!(preamble_is_root("# c\nROOT = TRUE\n"));
        assert!(!preamble_is_root("root = false\n"));
        assert!(!preamble_is_root("[*]\nroot = true\n"));
        assert!(!preamble_is_root(""));
    }

    #[test]
    fn parse_bool_accepts_true_and_false_only() {
        assert_eq!(parse_bool("true"), Some(true));
        assert_eq!(parse_bool("TRUE"), Some(true));
        assert_eq!(parse_bool("false"), Some(false));
        assert_eq!(parse_bool("False"), Some(false));
        assert_eq!(parse_bool("yes"), None);
    }

    #[test]
    fn end_of_line_is_read_from_the_nearest_matching_section() {
        let dir = std::env::temp_dir().join(format!("vix-ec-eol-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[*]\nend_of_line = CRLF\n[*.sh]\nend_of_line = lf\n",
        )
        .unwrap();
        std::fs::write(sub.join(".editorconfig"), "[*.cr]\nend_of_line = cr\n").unwrap();
        assert_eq!(end_of_line(&sub.join("a.txt")), Some("\r\n"));
        assert_eq!(end_of_line(&sub.join("a.sh")), Some("\n"));
        assert_eq!(end_of_line(&sub.join("a.cr")), Some("\r"));
        std::fs::write(sub.join(".editorconfig"), "[*]\nend_of_line = unset\n").unwrap();
        assert_eq!(end_of_line(&sub.join("a.txt")), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apply_kv_sets_each_property() {
        let mut r = Resolved::default();
        apply_kv(&mut r, "indent_style", "Tab");
        assert_eq!(r.indent_is_tab, Some(true));
        apply_kv(&mut r, "indent_style", "space");
        assert_eq!(r.indent_is_tab, Some(false));
        apply_kv(&mut r, "indent_style", "bogus");
        assert_eq!(r.indent_is_tab, Some(false));
        apply_kv(&mut r, "indent_size", "3");
        assert_eq!(r.indent_size, Some(3));
        apply_kv(&mut r, "indent_size", "tab");
        assert_eq!(r.indent_size, Some(3));
        apply_kv(&mut r, "tab_width", "8");
        assert_eq!(r.tab_width, Some(8));
        apply_kv(&mut r, "tab_width", "wide");
        assert_eq!(r.tab_width, Some(8));
        apply_kv(&mut r, "trim_trailing_whitespace", "true");
        assert_eq!(r.trim_trailing_whitespace, Some(true));
        apply_kv(&mut r, "insert_final_newline", "false");
        assert_eq!(r.insert_final_newline, Some(false));
        apply_kv(&mut r, "unknown_key", "1");
        assert_eq!(
            r,
            Resolved {
                indent_is_tab: Some(false),
                indent_size: Some(3),
                tab_width: Some(8),
                trim_trailing_whitespace: Some(true),
                insert_final_newline: Some(false),
            }
        );
    }

    #[test]
    fn resolve_stops_at_root_file() {
        let dir = std::env::temp_dir().join(format!("vix-ec-root-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join(".editorconfig"), "[*]\ntab_width = 8\n").unwrap();
        std::fs::write(
            sub.join(".editorconfig"),
            "root = true\n[*]\nindent_style = tab\n",
        )
        .unwrap();
        let r = resolve(&sub.join("main.rs"));
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(r.indent_is_tab, Some(true));
        assert_eq!(r.tab_width, None);
    }

    #[test]
    fn resolve_reads_nearest_with_root() {
        let dir = std::env::temp_dir().join(format!("vix-ec-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[*]\nindent_style = space\nindent_size = 4\n",
        )
        .unwrap();
        std::fs::write(sub.join(".editorconfig"), "[*.rs]\nindent_size = 2\n").unwrap();
        let r = resolve(&sub.join("main.rs"));
        // Nearer file overrides size; style inherited from the root file.
        assert_eq!(r.indent_is_tab, Some(false));
        assert_eq!(r.indent_size, Some(2));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A width past what an indent can sensibly be is ignored, in the file
    /// and in a hand-built `Resolved`.
    #[test]
    fn an_oversized_width_is_ignored() {
        for key in ["indent_size", "tab_width"] {
            for value in ["0", "17", "100000", "18446744073709551615"] {
                let mut r = Resolved::default();
                apply_kv(&mut r, "indent_style", "space");
                apply_kv(&mut r, key, value);
                assert_eq!((r.indent_size, r.tab_width), (None, None), "{key} {value}");
                assert_eq!(r.indent_string().as_deref(), Some("    "));
            }
        }
        let built = Resolved {
            indent_is_tab: Some(false),
            indent_size: Some(100_000),
            ..Resolved::default()
        };
        assert_eq!(built.indent_string().map(|s| s.len()), Some(16));
    }

    #[test]
    fn an_oversized_file_is_not_read() {
        let dir = std::env::temp_dir().join(format!("vix-ec-big-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = "root = true\n[*]\nindent_style = tab\n".to_string();
        text.push_str(&"# padding\n".repeat(200_000));
        std::fs::write(dir.join(".editorconfig"), text).unwrap();
        let r = resolve(&dir.join("a.txt"));
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(r.indent_is_tab, None);
    }

    /// Only a regular file is read: a pipe has no end to wait for.
    #[cfg(unix)]
    #[test]
    fn a_pipe_named_editorconfig_does_not_block() {
        let dir = std::env::temp_dir().join(format!("vix-ec-fifo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join(".editorconfig"))
            .status()
            .unwrap();
        assert!(made.success());
        let (tx, rx) = std::sync::mpsc::channel();
        let target = dir.join("a.txt");
        std::thread::spawn(move || {
            let _ = tx.send((resolve(&target), end_of_line(&target)));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(2));
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(got.expect("resolve returned"), (Resolved::default(), None));
    }
}
