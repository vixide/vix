//! Secrets out of the text an MCP client reads (T1067). `vix --mcp` already
//! refuses secret files by name (`.env`, keys, `.git/`); this also takes out
//! a credential pasted into an ordinary file before the text leaves: every
//! file text a tool or resource returns goes through [`redact`].
//!
//! The rules are the shapes of `scripts/secret-patterns` (a test keeps the two
//! the same), plus whole private-key blocks and `password=`-style assignments.
//! Each match becomes a marker such as `[redacted by vix: GitHub token]`; a
//! private-key block keeps its line count, so line numbers (and
//! `suggest_edit` ranges) still match the file.

use std::sync::OnceLock;

use regex::Regex;

/// The marker that replaces a match of the rule called `name`.
fn marker(name: &str) -> String {
    format!("[redacted by vix: {name}]")
}

/// One token rule: its name, its shape, which characters may not touch it on
/// each side, and whether it must look random (a digit and a letter after its
/// first "-").
struct Rule {
    name: &'static str,
    shape: &'static str,
    word_before: fn(char) -> bool,
    word_after: Option<fn(char) -> bool>,
    random: bool,
}

fn upper_alnum(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit()
}
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
}
fn word_dash(c: char) -> bool {
    word(c) || c == '-'
}

/// The token rules of `scripts/secret-patterns`, in its order (the private-key
/// rule is the block pattern below).
const RULES: &[Rule] = &[
    Rule {
        name: "AWS access key id",
        shape: "AKIA[0-9A-Z]{16}",
        word_before: upper_alnum,
        word_after: Some(upper_alnum),
        random: false,
    },
    Rule {
        name: "GitHub token",
        shape: "gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{82}",
        word_before: word,
        word_after: Some(word),
        random: false,
    },
    Rule {
        name: "Slack token",
        shape: "xox[baprs]-[0-9]{6,}-[0-9A-Za-z-]{8,}",
        word_before: alnum,
        word_after: None,
        random: false,
    },
    Rule {
        name: "Anthropic API key",
        shape: "sk-ant-[A-Za-z0-9_-]{32,}",
        word_before: word_dash,
        word_after: None,
        random: false,
    },
    Rule {
        name: "OpenAI-style API key",
        shape: "sk-[A-Za-z0-9_-]{40,}",
        word_before: word_dash,
        word_after: None,
        random: true,
    },
];

/// A whole PEM private-key block, BEGIN to END.
const KEY_BLOCK: &str = r"(?s)-----BEGIN ([A-Z0-9]+ )*PRIVATE KEY( BLOCK)?-----.*?-----END ([A-Z0-9]+ )*PRIVATE KEY( BLOCK)?-----";
/// A `password=`-style assignment: the key, the separator, an optional quote,
/// then the value (redacted).
const ASSIGNMENT: &str = r#"(?im)(?:^|[^A-Za-z0-9])(?:[A-Za-z0-9]+[_-])*(password|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret)([ \t]*[:=][ \t]*)(["']?)([^\s"'#,;)]{4,})"#;

struct Compiled {
    rules: Vec<Regex>,
    key: Regex,
    assignment: Regex,
}

fn compiled() -> &'static Compiled {
    static C: OnceLock<Compiled> = OnceLock::new();
    C.get_or_init(|| Compiled {
        // The patterns are constants, checked by the tests; one that does
        // not compile matches nothing rather than taking the server down.
        rules: RULES
            .iter()
            .map(|r| Regex::new(r.shape).unwrap_or_else(|_| never()))
            .collect(),
        key: Regex::new(KEY_BLOCK).unwrap_or_else(|_| never()),
        assignment: Regex::new(ASSIGNMENT).unwrap_or_else(|_| never()),
    })
}

/// A regex that matches nothing.
fn never() -> Regex {
    Regex::new("[^\\s\\S]").unwrap_or_else(|_| never())
}

/// The part after the first "-" holds a digit and a letter.
fn looks_random(s: &str) -> bool {
    let tail = s.split_once('-').map_or(s, |(_, t)| t);
    tail.chars().any(|c| c.is_ascii_digit()) && tail.chars().any(|c| c.is_ascii_alphabetic())
}

/// `text` with every secret replaced by a marker, and how many were.
#[must_use]
pub fn redact(text: &str) -> (String, usize) {
    let c = compiled();
    // One entry per redaction (a counter would need checked arithmetic).
    let mut found: Vec<()> = Vec::new();
    // Private-key blocks first: a marker, then the block's line breaks.
    let mut out = c
        .key
        .replace_all(text, |caps: &regex::Captures<'_>| {
            found.push(());
            let lines = caps.get(0).map_or(0, |m| m.as_str().matches('\n').count());
            format!("{}{}", marker("private key"), "\n".repeat(lines))
        })
        .into_owned();
    for (rule, re) in RULES.iter().zip(&c.rules) {
        let mut next = String::with_capacity(out.len());
        let mut last = 0;
        for m in re.find_iter(&out) {
            let before = out.get(..m.start()).and_then(|s| s.chars().next_back());
            let after = out.get(m.end()..).and_then(|s| s.chars().next());
            let bounded = before.is_none_or(|ch| !(rule.word_before)(ch))
                && rule
                    .word_after
                    .is_none_or(|f| after.is_none_or(|ch| !f(ch)));
            if !bounded || (rule.random && !looks_random(m.as_str())) {
                continue;
            }
            next.push_str(out.get(last..m.start()).unwrap_or_default());
            next.push_str(&marker(rule.name));
            last = m.end();
            found.push(());
        }
        next.push_str(out.get(last..).unwrap_or_default());
        out = next;
    }
    // Assignments last, leaving a value that is a marker already alone; a
    // value followed by "," or ")" is code (a field type, an argument), not a
    // setting.
    let mut next = String::with_capacity(out.len());
    let mut last = 0;
    for caps in c.assignment.captures_iter(&out) {
        let (Some(whole), Some(value)) = (caps.get(0), caps.get(4)) else {
            continue;
        };
        let follows = out.get(value.end()..).and_then(|s| s.chars().next());
        if value.as_str().starts_with("[redacted") || matches!(follows, Some(',' | ')')) {
            continue;
        }
        next.push_str(out.get(last..value.start()).unwrap_or_default());
        next.push_str(&marker("password"));
        last = value.end();
        let _ = whole;
        found.push(());
    }
    next.push_str(out.get(last..).unwrap_or_default());
    (next, found.len())
}

#[cfg(test)]
#[path = "redact_tests.rs"]
mod tests;
