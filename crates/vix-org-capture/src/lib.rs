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
#![warn(clippy::string_slice)]

//! Org-capture: template-driven capture, in the shape of Emacs
//! `org-capture-templates` — a template with `%^{Prompt}`-style placeholders,
//! wrapped as a headline/item/checkbox/table-row, and filed at a target
//! location (the cursor, a node by `:ID:`, a file, a headline within a file,
//! or a date-tree). See `crates/vix-org-capture/spec/index.md` for the design.
//!
//! This crate is pure: it has no notion of "now", the active editor, or the
//! filesystem. The host collects prompt answers, builds a [`Context`], reads
//! and writes files, and calls into these functions to do the text shaping.
//!
//! # Pipeline
//!
//! 1. [`Target::parse`] reads the template's `target` string.
//! 2. [`extract_prompts`] / [`wants_tags`] tell the host which questions to ask;
//!    [`preview`] renders the half-answered template while it does.
//! 3. [`expand`] substitutes answers, tags and [`Context`] values.
//! 4. [`wrap_entry`] gives the text its entry shape (headline, item, ...).
//! 5. One of [`insert_top_level`], [`insert_under_headline`],
//!    [`insert_under_id`] or [`insert_datetree`] splices it into the target
//!    file's text and returns the new text.
//!
//! # Text model
//!
//! File text is handled as `\n`-split lines; the insert functions return
//! `lines.join("\n")`, so a file's trailing newline survives as a final empty
//! line. Headlines are recognised as one or more `*` followed by a space, and
//! titles are compared case-insensitively with a trailing `:tag:` block
//! ignored (except in the date tree, which matches titles exactly). Property
//! drawers are skipped when inserting at the *top* of a subtree so the entry
//! lands after them, not inside them.

// ----- Template shape --------------------------------------------------------

pub use vix_settings::EntryType;

/// The char at `i`, or NUL past the end of `chars`: the end-of-template
/// sentinel (the scanners below stop at the end before reading it).
fn ch(chars: &[char], i: usize) -> char {
    chars.get(i).copied().unwrap_or('\0')
}

/// The chars between `from` and `to`; empty for a range that is not inside `chars`.
fn span(chars: &[char], from: usize, to: usize) -> &[char] {
    chars.get(from..to).unwrap_or(&[])
}

/// `from + step`; an index past the top of `usize` is past any text.
fn ahead(from: usize, step: usize) -> usize {
    add_or(from, step, usize::MAX)
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// Where a captured entry is filed, parsed from a template's `target` string.
///
/// Mirrors the destinations of Emacs `org-capture-templates`; the payload
/// strings are left unexpanded (no `~`, no relative-path resolution -- the host does that).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Insert at the cursor in the active buffer (the default).
    Cursor,
    /// File under the headline/node carrying `:ID: <id>` (`id:<ID>`).
    Id(String),
    /// Append to the end of a file (`file:<path>`).
    File(String),
    /// File under a specific headline in a file, creating it if absent
    /// (`file+headline:<path>#<Headline>`).
    FileHeadline(String, String),
    /// File under today's `Year > Month > Day` outline tree in a file (`file+datetree:<path>`).
    FileDatetree(String),
}

impl Target {
    /// Parse a template's `target` string. Anything unrecognized (including
    /// `"cursor"` and the empty string) is [`Target::Cursor`].
    ///
    /// A `file+headline:` target with no `#Headline` part degrades to
    /// [`Target::File`] (append to the file) rather than failing.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_org_capture::Target;
    ///
    /// assert_eq!(
    ///     Target::parse("file+headline:notes.org#Inbox"),
    ///     Target::FileHeadline("notes.org".into(), "Inbox".into())
    /// );
    /// assert_eq!(Target::parse("file+headline:notes.org"), Target::File("notes.org".into()));
    /// assert_eq!(Target::parse("whatever"), Target::Cursor);
    /// ```
    #[must_use]
    pub fn parse(raw: &str) -> Target {
        let raw = raw.trim();
        // `file+headline:` and `file+datetree:` must be tried before plain
        // `file:` -- they do not share its prefix, but keep the more specific
        // forms first so a future overlap cannot shadow them.
        if let Some(id) = raw.strip_prefix("id:") {
            return Target::Id(id.trim().to_string());
        }
        if let Some(rest) = raw.strip_prefix("file+headline:") {
            return rest.split_once('#').map_or_else(
                || Target::File(rest.trim().to_string()),
                |(path, headline)| {
                    Target::FileHeadline(path.trim().to_string(), headline.trim().to_string())
                },
            );
        }
        if let Some(path) = raw.strip_prefix("file+datetree:") {
            return Target::FileDatetree(path.trim().to_string());
        }
        if let Some(path) = raw.strip_prefix("file:") {
            return Target::File(path.trim().to_string());
        }
        Target::Cursor
    }
}

pub use vix_settings::CaptureTemplate;

// ----- Placeholder extraction ------------------------------------------------

/// One `%^{Label}` (optionally `%^{Label|Default}`) field prompt, in the order
/// it appears in the template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPrompt {
    /// The prompt's label (shown as the prompt title).
    pub label: String,
    /// The prompt's pre-filled default text (empty if none given) — the
    /// first entry of `choices`, if any.
    pub default: String,
    /// The full `|`-delimited candidate list after the label, in order, e.g.
    /// `%^{Priority|0|0|1|2}` yields `["0", "0", "1", "2"]`. Empty when the
    /// template gave no `|choices` at all (a plain free-text prompt).
    pub choices: Vec<String>,
}

/// Every `%^{...}` field prompt in `template`, in order.
///
/// A `%^{` with no closing `}` is not a prompt and is skipped.
///
/// # Examples
///
/// ```
/// use vix_org_capture::extract_prompts;
///
/// let prompts = extract_prompts("* %^{Title} %^{Priority|A|B}");
/// assert_eq!(prompts[0].label, "Title");
/// assert_eq!(prompts[1].choices, ["A", "B"]);
/// assert_eq!(prompts[1].default, "A");
/// ```
#[must_use]
pub fn extract_prompts(template: &str) -> Vec<FieldPrompt> {
    let chars: Vec<char> = template.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while chars.get(i).is_some() {
        if ch(&chars, i) == '%'
            && chars.get(ahead(i, 1)) == Some(&'^')
            && chars.get(ahead(i, 2)) == Some(&'{')
            && let Some(close) = find_char(&chars, ahead(i, 3), '}')
        {
            let inner: String = span(&chars, ahead(i, 3), close).iter().collect();
            let mut parts = inner.split('|');
            let label = parts.next().unwrap_or("").to_string();
            let choices: Vec<String> = parts.map(str::to_string).collect();
            // A prompt with no choices has an empty default.
            let mut default = String::new();
            if let Some(first) = choices.first() {
                default.clone_from(first);
            }
            out.push(FieldPrompt {
                label,
                default,
                choices,
            });
            i = ahead(close, 1);
            continue;
        }
        i = ahead(i, 1);
    }
    out
}

/// Whether `template` contains a `%^g`/`%^G` tag prompt.
///
/// # Examples
///
/// ```
/// assert!(vix_org_capture::wants_tags("* x %^g"));
/// assert!(!vix_org_capture::wants_tags("* x"));
/// ```
#[must_use]
pub fn wants_tags(template: &str) -> bool {
    let chars: Vec<char> = template.chars().collect();
    chars.windows(3).any(|w| matches!(w, ['%', '^', 'g' | 'G']))
}

/// Index of the first `target` at or after `from` in `chars`, if any.
fn find_char(chars: &[char], from: usize, target: char) -> Option<usize> {
    (from..chars.len()).find(|&i| ch(chars, i) == target)
}

// ----- Expansion --------------------------------------------------------------

/// Point-in-time values available for placeholder expansion, built by the host
/// from the active editor state and the current date/time.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// Four-digit year.
    pub year: i32,
    /// Month, 1-12.
    pub month: u32,
    /// Day of month, 1-31.
    pub day: u32,
    /// Hour, 0-23.
    pub hour: u32,
    /// Minute, 0-59.
    pub minute: u32,
    /// Short weekday name (`"Mon"`..`"Sun"`).
    pub weekday: String,
    /// `%a`: a link back to where capture was invoked.
    pub annotation: String,
    /// `%i`: the active selection, if any.
    pub initial: String,
    /// `%f`: the active file's name.
    pub file_name: String,
    /// `%F`: the active file's full path.
    pub file_path: String,
    /// `%c`: the system clipboard's contents.
    pub clipboard: String,
}

impl Context {
    /// `YYYY-MM-DD Weekday`, the body of an Org timestamp (no brackets).
    fn date(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {}",
            self.year, self.month, self.day, self.weekday
        )
    }

    /// [`Context::date`] plus ` HH:MM`.
    fn date_time(&self) -> String {
        format!("{} {:02}:{:02}", self.date(), self.hour, self.minute)
    }
}

/// `strftime`-lite: `%Y` `%m` `%d` `%H` `%M` `%a` `%%`. Unrecognized `%x`
/// sequences pass through unchanged. Used for `%<...>` placeholders; a
/// hand-rolled subset because the crate has no clock or date dependency.
fn strftime(fmt: &str, ctx: &Context) -> String {
    use std::fmt::Write as _;
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if ch(&chars, i) == '%' && ahead(i, 1) < chars.len() {
            match ch(&chars, ahead(i, 1)) {
                'Y' => {
                    let _ = write!(out, "{:04}", ctx.year);
                }
                'm' => {
                    let _ = write!(out, "{:02}", ctx.month);
                }
                'd' => {
                    let _ = write!(out, "{:02}", ctx.day);
                }
                'H' => {
                    let _ = write!(out, "{:02}", ctx.hour);
                }
                'M' => {
                    let _ = write!(out, "{:02}", ctx.minute);
                }
                'a' => out.push_str(&ctx.weekday),
                '%' => out.push('%'),
                other => {
                    out.push('%');
                    out.push(other);
                }
            }
            i = ahead(i, 2);
        } else {
            out.push(ch(&chars, i));
            i = ahead(i, 1);
        }
    }
    out
}

/// The result of expanding a template.
#[derive(Debug, Clone)]
pub struct Expansion {
    /// The expanded text.
    pub text: String,
    /// Char offset into `text` where `%?` appeared, if the template had one —
    /// where the cursor should land once the entry is filed.
    pub cursor_offset: Option<usize>,
}

/// Expand `template`: `%^{}` placeholders are replaced by `answers` in the
/// order [`extract_prompts`] returns them; `%^g`/`%^G` is replaced by `tags`
/// (formatted by the caller, e.g. `":work:urgent:"`); `%t`/`%T`/`%u`/`%U`,
/// `%<...>`, `%a`, `%i`, `%f`, `%F`, `%c` come from `ctx`; `%?` is not
/// inserted but recorded as `cursor_offset`; `%%` is a literal `%`.
///
/// Missing answers expand to the empty string, and a `%` that starts no
/// recognised sequence is kept literally -- expansion never fails.
///
/// # Examples
///
/// ```
/// use vix_org_capture::{expand, Context};
///
/// let ctx = Context { year: 2026, month: 3, day: 9, weekday: "Mon".into(), ..Context::default() };
/// let out = expand("* %^{Title} %t%?", &["Buy milk".to_string()], None, &ctx);
/// assert_eq!(out.text, "* Buy milk <2026-03-09 Mon>");
/// assert_eq!(out.cursor_offset, Some(out.text.chars().count()));
/// ```
#[must_use]
pub fn expand(template: &str, answers: &[String], tags: Option<&str>, ctx: &Context) -> Expansion {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut cursor_offset = None;
    let mut answer_idx = 0;
    let mut i = 0;
    while i < chars.len() {
        if ch(&chars, i) != '%' {
            out.push(ch(&chars, i));
            i = ahead(i, 1);
            continue;
        }
        // A lone trailing `%` is literal.
        let Some(&next) = chars.get(ahead(i, 1)) else {
            out.push('%');
            i = ahead(i, 1);
            continue;
        };
        if let Some(text) = simple_placeholder(next, ctx) {
            out.push_str(&text);
            i = ahead(i, 2);
            continue;
        }
        match next {
            '%' => {
                out.push('%');
                i = ahead(i, 2);
            }
            '?' => {
                // Counted in chars, not bytes, to match the editor's addressing.
                // If `%?` appears more than once, the last one wins.
                cursor_offset = Some(out.chars().count());
                i = ahead(i, 2);
            }
            '<' => {
                if let Some(close) = find_char(&chars, ahead(i, 2), '>') {
                    let fmt: String = span(&chars, ahead(i, 2), close).iter().collect();
                    out.push_str(&strftime(&fmt, ctx));
                    i = ahead(close, 1);
                } else {
                    // No closing `>`: keep the `%` and rescan the rest as text.
                    out.push('%');
                    i = ahead(i, 1);
                }
            }
            '^' => {
                i = expand_caret(&chars, i, answers, &mut answer_idx, tags, &mut out);
            }
            // Unknown sequence: emit `%` and let the next char be scanned as
            // ordinary text (so `%z` stays `%z`).
            _ => {
                out.push('%');
                i = ahead(i, 1);
            }
        }
    }
    Expansion {
        text: out,
        cursor_offset,
    }
}

/// The substitution for one of the simple, no-argument placeholders
/// (`%t`/`%T`/`%u`/`%U`/`%a`/`%i`/`%f`/`%F`/`%c`), or `None` if `c` isn't one
/// of them (the caller falls through to the remaining `%`-sequences).
fn simple_placeholder(c: char, ctx: &Context) -> Option<String> {
    Some(match c {
        't' => format!("<{}>", ctx.date()),
        'T' => format!("<{}>", ctx.date_time()),
        'u' => format!("[{}]", ctx.date()),
        'U' => format!("[{}]", ctx.date_time()),
        'a' => ctx.annotation.clone(),
        'i' => ctx.initial.clone(),
        'f' => ctx.file_name.clone(),
        'F' => ctx.file_path.clone(),
        'c' => ctx.clipboard.clone(),
        _ => return None,
    })
}

/// Handle a `%^...` sequence starting at `i` (`%^{Prompt}` or `%^g`/`%^G`),
/// appending its substitution to `out` and returning the index to resume scanning from.
fn expand_caret(
    chars: &[char],
    i: usize,
    answers: &[String],
    answer_idx: &mut usize,
    tags: Option<&str>,
    out: &mut String,
) -> usize {
    // Prompt answers are consumed positionally: the n-th `%^{}` takes
    // `answers[n]`, matching the order [`extract_prompts`] reports.
    match chars.get(ahead(i, 2)) {
        Some('{') => {
            if let Some(close) = find_char(chars, ahead(i, 3), '}') {
                out.push_str(answers.get(*answer_idx).map_or("", String::as_str));
                *answer_idx = ahead(*answer_idx, 1);
                ahead(close, 1)
            } else {
                out.push('%');
                ahead(i, 1)
            }
        }
        Some('g' | 'G') => {
            out.push_str(tags.unwrap_or(""));
            ahead(i, 3)
        }
        _ => {
            out.push('%');
            ahead(i, 1)
        }
    }
}

/// A live preview of `template` while its `%^{}`/`%^g` prompts are still
/// being answered — the shape shown to the user filling in a capture, so
/// they can see the whole template instead of an isolated prompt box.
/// Answered fields (the first `answers.len()` of `prompts`, in order) are
/// substituted for real; the field at `current` (if any) renders as
/// `‹Label›`; every other not-yet-answered field renders as `[Label]`.
/// `%^g`/`%^G` renders as `tags` if given, `‹Tags›` if `tags_current`, else
/// `[Tags]` (only when the template actually has one — see [`wants_tags`]).
/// Every other placeholder (`%t`, `%a`, `%i`, …) is fully expanded from
/// `ctx`, same as [`expand`]. `%?` is dropped, same as final filing.
///
/// # Examples
///
/// ```
/// use vix_org_capture::{extract_prompts, preview, Context};
///
/// let tpl = "* %^{Title} / %^{Where}";
/// let prompts = extract_prompts(tpl);
/// let text = preview(tpl, &prompts, &["Hi".to_string()], Some(1), None, false, &Context::default());
/// assert_eq!(text, "* Hi / \u{2039}Where\u{203a}");
/// ```
#[must_use]
pub fn preview(
    template: &str,
    prompts: &[FieldPrompt],
    answers: &[String],
    current: Option<usize>,
    tags: Option<&str>,
    tags_current: bool,
    ctx: &Context,
) -> String {
    // Reuse `expand` by feeding it display strings as the "answers", so the
    // preview and the real filing cannot disagree about placeholder handling.
    let placeholders: Vec<String> = prompts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            answers.get(i).cloned().unwrap_or_else(|| {
                if Some(i) == current {
                    format!("\u{2039}{}\u{203a}", p.label)
                } else {
                    format!("[{}]", p.label)
                }
            })
        })
        .collect();
    let tag_display = tags.map(str::to_string).or_else(|| {
        wants_tags(template).then(|| {
            if tags_current {
                "\u{2039}Tags\u{203a}".to_string()
            } else {
                "[Tags]".to_string()
            }
        })
    });
    expand(template, &placeholders, tag_display.as_deref(), ctx).text
}

// ----- Wrapping -----------------------------------------------------------

/// Wrap `expanded` as `entry_type` — e.g. prefix `* ` for [`EntryType::Entry`]
/// when its first line isn't already a headline. A no-op when the first line
/// already has the expected shape.
///
/// Only the first line is inspected or changed; [`EntryType::Plain`] is always
/// a no-op. A table line is only wrapped in `| ... |` when it does not already
/// start with `|`.
///
/// # Examples
///
/// ```
/// use vix_org_capture::{wrap_entry, EntryType};
///
/// assert_eq!(wrap_entry(EntryType::Entry, "Buy milk"), "* Buy milk");
/// assert_eq!(wrap_entry(EntryType::CheckItem, "- [ ] done already"), "- [ ] done already");
/// ```
#[must_use]
pub fn wrap_entry(entry_type: EntryType, expanded: &str) -> String {
    let mut lines: Vec<String> = expanded.split('\n').map(str::to_string).collect();
    if let Some(first) = lines.first_mut() {
        match entry_type {
            EntryType::Entry if headline_stars(first).is_none() => *first = format!("* {first}"),
            EntryType::Item if !first.trim_start().starts_with(['-', '+']) => {
                *first = format!("- {first}");
            }
            EntryType::CheckItem if !first.trim_start().starts_with("- [") => {
                *first = format!("- [ ] {first}");
            }
            EntryType::TableLine if !first.trim().starts_with('|') => {
                *first = format!("| {first} |");
            }
            EntryType::Entry
            | EntryType::Item
            | EntryType::CheckItem
            | EntryType::TableLine
            | EntryType::Plain => {}
        }
    }
    lines.join("\n")
}

// ----- Placement helpers ----------------------------------------------------

/// The number of leading `*` on a headline line (followed by a space), else
/// `None`.
fn headline_stars(line: &str) -> Option<usize> {
    // `*` is one byte, so the byte-length difference is the star count.
    let stars = sub_or(line.len(), line.trim_start_matches('*').len(), 0);
    (stars > 0 && after_stars(line, stars).starts_with(' ')).then_some(stars)
}

/// `line` past its first `stars` bytes.
///
/// `stars` must come from [`headline_stars`] (or the same leading-`*` count),
/// so it only ever spans ASCII `*` bytes and is a char boundary.
fn after_stars(line: &str, stars: usize) -> &str {
    line.get(stars..).unwrap_or("")
}

/// Strip a trailing ` :tag:tag:` block from a headline's text, if present.
fn strip_tags(text: &str) -> &str {
    // Org tags are `:a:b:` after a space, of letters, digits and `_@#%`; the check
    // avoids eating a title that merely ends in a colon-bearing word.
    if let Some((head, tail)) = text.rsplit_once(" :")
        && let Some(tags) = tail.strip_suffix(':')
        && !tags.is_empty()
        && tags
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%' | ':'))
    {
        return head.trim_end();
    }
    text
}

/// Locate a headline titled `title` (case-insensitive, tags ignored) anywhere
/// in `lines`, returning its `(index, level)`.
fn find_headline(lines: &[String], title: &str) -> Option<(usize, usize)> {
    let want = title.trim().to_ascii_lowercase();
    lines.iter().enumerate().find_map(|(i, l)| {
        let stars = headline_stars(l)?;
        (strip_tags(after_stars(l, stars).trim()).to_ascii_lowercase() == want)
            .then_some((i, stars))
    })
}

/// The end of the subtree starting at `lines[start]` (a headline at `level`):
/// the index of the next headline at `level` or shallower, or `lines.len()`.
fn subtree_end(lines: &[String], start: usize, level: usize) -> usize {
    (ahead(start, 1)..lines.len())
        .find(|&i| {
            lines
                .get(i)
                .and_then(|l| headline_stars(l))
                .is_some_and(|s| s <= level)
        })
        .unwrap_or(lines.len())
}

/// Where a new child of the headline at `headline_idx` should start: right
/// after the headline, skipping its property drawer if one immediately
/// follows.
fn child_insert_point(lines: &[String], headline_idx: usize) -> usize {
    // Insert before existing children (prepend), but after the headline's own
    // `:PROPERTIES:` drawer, which Org requires to sit directly under it.
    let mut i = ahead(headline_idx, 1);
    if lines
        .get(i)
        .is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:"))
    {
        i = skip_drawer(lines, i);
    }
    i
}

/// The index just past the `:PROPERTIES:` drawer that opens at `open` (an
/// unterminated drawer is left as found: the index of its last line).
fn skip_drawer(lines: &[String], open: usize) -> usize {
    let mut i = ahead(open, 1);
    while lines
        .get(i)
        .is_some_and(|l| !l.trim().eq_ignore_ascii_case(":END:"))
    {
        i = ahead(i, 1);
    }
    if i < lines.len() { ahead(i, 1) } else { i }
}

/// The end of the file's front matter: leading blank lines, an optional
/// file-level `:PROPERTIES:`/`:END:` drawer, then any run of `#+` lines.
fn front_matter_end(lines: &[String]) -> usize {
    let mut i = 0;
    while lines.get(i).is_some_and(|l| l.trim().is_empty()) {
        i = ahead(i, 1);
    }
    if lines
        .get(i)
        .is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:"))
    {
        i = skip_drawer(lines, i);
    }
    while lines
        .get(i)
        .is_some_and(|l| l.trim_start().starts_with("#+") || l.trim().is_empty())
    {
        i = ahead(i, 1);
    }
    i
}

/// Insert `block` at line index `at`, padded by `empty_lines` blank lines on
/// both sides.
fn splice(lines: &mut Vec<String>, at: usize, block: Vec<String>, empty_lines: u8) {
    // The same padding goes before and after, mirroring Org's `:empty-lines`.
    let pad = vec![String::new(); usize::from(empty_lines)];
    let mut insert = pad.clone();
    insert.extend(block);
    insert.extend(pad);
    // Inserted one by one (O(n*m)); capture entries are a handful of lines.
    for (offset, line) in insert.into_iter().enumerate() {
        lines.insert(ahead(at, offset), line);
    }
}

/// Shift every headline's star count in `entry_lines` so its first line sits
/// one level deeper than `target_level` (a no-op if the first line isn't a
/// headline — plain/item/table entries have no notion of level).
fn bump_stars(entry_lines: &[String], target_level: usize) -> Vec<String> {
    let Some(first_stars) = entry_lines.first().and_then(|l| headline_stars(l)) else {
        return entry_lines.to_vec();
    };
    // Every headline shifts by the same delta so the entry's internal
    // hierarchy is preserved; `.max(1)` guards against going below one star.
    let Some(delta) = i64::try_from(ahead(target_level, 1))
        .ok()
        .zip(i64::try_from(first_stars).ok())
        .and_then(|(want, have)| want.checked_sub(have))
    else {
        return entry_lines.to_vec();
    };
    entry_lines
        .iter()
        .map(|l| match headline_stars(l) {
            Some(s) => {
                let new_s = i64::try_from(s)
                    .ok()
                    .and_then(|s| s.checked_add(delta))
                    .map_or(1, |n| n.max(1));
                let new_s = usize::try_from(new_s).unwrap_or(1);
                format!("{}{}", "*".repeat(new_s), after_stars(l, s))
            }
            None => l.clone(),
        })
        .collect()
}

/// Insert `entry` at the top or bottom of `file_text` (a `file:` target),
/// after/before any leading front matter, padded by `empty_lines`.
///
/// `prepend` places the entry after the front matter (blank lines, a file
/// `:PROPERTIES:` drawer and `#+` keyword lines); otherwise it goes at the very
/// end of the text.
///
/// # Examples
///
/// ```
/// use vix_org_capture::insert_top_level;
///
/// let out = insert_top_level("#+TITLE: T\n* A", "* B", true, 0);
/// assert_eq!(out, "#+TITLE: T\n* B\n* A");
/// ```
#[must_use]
pub fn insert_top_level(file_text: &str, entry: &str, prepend: bool, empty_lines: u8) -> String {
    let mut lines: Vec<String> = file_text.split('\n').map(str::to_string).collect();
    let entry_lines: Vec<String> = entry.split('\n').map(str::to_string).collect();
    let at = if prepend {
        front_matter_end(&lines)
    } else {
        lines.len()
    };
    splice(&mut lines, at, entry_lines, empty_lines);
    lines.join("\n")
}

/// Insert `entry` as a child of the headline titled `headline` in
/// `file_text` (a `file+headline:` target), creating that headline at the
/// end of the file first if it doesn't already exist.
///
/// The entry's headline levels are shifted to sit one deeper than the target
/// headline. `prepend` puts it before the headline's existing children (after
/// any property drawer); otherwise at the end of its subtree.
///
/// # Examples
///
/// ```
/// use vix_org_capture::insert_under_headline;
///
/// let out = insert_under_headline("* Inbox", "Inbox", "* Task", false, 0);
/// assert_eq!(out, "* Inbox\n** Task");
/// ```
#[must_use]
pub fn insert_under_headline(
    file_text: &str,
    headline: &str,
    entry: &str,
    prepend: bool,
    empty_lines: u8,
) -> String {
    let mut lines: Vec<String> = file_text.split('\n').map(str::to_string).collect();
    let title = headline.trim();
    // Missing headline: create it as a new level-1 headline at the end.
    let h_idx = find_headline(&lines, title).map_or_else(
        || create_child_headline(&mut lines, None, 1, title),
        |(i, _)| i,
    );
    let level = lines
        .get(h_idx)
        .and_then(|l| headline_stars(l))
        .unwrap_or(1);
    let entry_lines: Vec<String> = entry.split('\n').map(str::to_string).collect();
    let bumped = bump_stars(&entry_lines, level);
    let at = if prepend {
        child_insert_point(&lines, h_idx)
    } else {
        subtree_end(&lines, h_idx, level)
    };
    splice(&mut lines, at, bumped, empty_lines);
    lines.join("\n")
}

/// Insert `entry` as a child of the headline/file-level node carrying
/// `:ID: id` (an `id:` target). Returns `None` if no such id is present in
/// `file_text`.
///
/// The owner is the nearest headline *above* the `:ID:` line; an id in a
/// file-level drawer (no headline above it) files the entry at the file's
/// top level instead. Matching is on the trimmed id value, case-sensitive.
///
/// # Examples
///
/// ```
/// use vix_org_capture::insert_under_id;
///
/// let text = "* Project\n:PROPERTIES:\n:ID: abc\n:END:";
/// let out = insert_under_id(text, "abc", "* Note", false, 0).unwrap();
/// assert!(out.ends_with("\n** Note"));
/// assert!(insert_under_id(text, "nope", "* Note", false, 0).is_none());
/// ```
#[must_use]
pub fn insert_under_id(
    file_text: &str,
    id: &str,
    entry: &str,
    prepend: bool,
    empty_lines: u8,
) -> Option<String> {
    let mut lines: Vec<String> = file_text.split('\n').map(str::to_string).collect();
    let id = id.trim();
    let id_line = lines.iter().position(|l| {
        let t = l.trim();
        t.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(":ID:"))
            && t.get(4..).is_some_and(|v| v.trim() == id)
    })?;
    let owner = (0..id_line)
        .rev()
        .find_map(|i| lines.get(i).and_then(|l| headline_stars(l)).map(|s| (i, s)));
    let entry_lines: Vec<String> = entry.split('\n').map(str::to_string).collect();
    if let Some((h_idx, level)) = owner {
        let bumped = bump_stars(&entry_lines, level);
        let at = if prepend {
            child_insert_point(&lines, h_idx)
        } else {
            subtree_end(&lines, h_idx, level)
        };
        splice(&mut lines, at, bumped, empty_lines);
    } else {
        let at = if prepend {
            front_matter_end(&lines)
        } else {
            lines.len()
        };
        splice(&mut lines, at, entry_lines, empty_lines);
    }
    Some(lines.join("\n"))
}

// ----- Date tree --------------------------------------------------------------

/// English month names indexed by `month - 1`; Org date-tree titles are not localized.
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The `Year` / `Year-Month MonthName` / `Year-Month-Day Weekday` headline
/// titles for a date tree, from `ctx`'s date.
#[must_use]
pub fn datetree_path(ctx: &Context) -> [String; 3] {
    let month_name = ctx
        .month
        .checked_sub(1)
        .and_then(|i| MONTH_NAMES.get(usize::try_from(i).ok()?))
        .copied()
        .unwrap_or("");
    [
        format!("{:04}", ctx.year),
        format!("{:04}-{:02} {month_name}", ctx.year, ctx.month),
        format!(
            "{:04}-{:02}-{:02} {}",
            ctx.year, ctx.month, ctx.day, ctx.weekday
        ),
    ]
}

/// Find a direct child of `parent` (or, if `parent` is `None`, a top-level
/// headline) at `level` whose title matches `title` exactly.
fn find_child_headline(
    lines: &[String],
    parent: Option<usize>,
    level: usize,
    title: &str,
) -> Option<usize> {
    let (start, end) = match parent {
        None => (0, lines.len()),
        Some(p) => (ahead(p, 1), subtree_end(lines, p, sub_or(level, 1, 0))),
    };
    (start..end).find(|&i| {
        lines.get(i).is_some_and(|l| {
            headline_stars(l) == Some(level) && after_stars(l, level).trim() == title
        })
    })
}

/// Append a new headline at `level` as the last child of `parent` (or at the
/// end of the file if `parent` is `None`), returning its line index.
fn create_child_headline(
    lines: &mut Vec<String>,
    parent: Option<usize>,
    level: usize,
    title: &str,
) -> usize {
    let at = match parent {
        None if lines.iter().all(|l| l.trim().is_empty()) => {
            lines.clear();
            0
        }
        None => lines.len(),
        Some(p) => subtree_end(lines, p, sub_or(level, 1, 0)),
    };
    // Only pad top-level appends with a separating blank line; a freshly
    // created child headline nests directly under its parent, no gap.
    let need_blank = parent.is_none()
        && at
            .checked_sub(1)
            .and_then(|before| lines.get(before))
            .is_some_and(|l| !l.trim().is_empty());
    let mut block = Vec::new();
    if need_blank {
        block.push(String::new());
    }
    block.push(format!("{} {title}", "*".repeat(level)));
    for (offset, line) in block.into_iter().enumerate() {
        lines.insert(ahead(at, offset), line);
    }
    ahead(at, usize::from(need_blank))
}

/// Insert `entry` under the dated subtree for `ctx`'s date in `file_text` (a
/// `file+datetree:` target), creating the `Year > Month > Day` headline chain
/// as needed.
///
/// Existing Year / Month / Day headlines are reused (matched by exact title),
/// so repeated captures on one day accumulate under one node. The entry is
/// nested at level 4 (under the level-3 day headline).
///
/// # Examples
///
/// ```
/// use vix_org_capture::{insert_datetree, Context};
///
/// let ctx = Context { year: 2026, month: 3, day: 9, weekday: "Mon".into(), ..Context::default() };
/// let out = insert_datetree("", &ctx, "* Task", false, 0);
/// assert_eq!(out, "* 2026\n** 2026-03 March\n*** 2026-03-09 Mon\n**** Task");
/// ```
#[must_use]
pub fn insert_datetree(
    file_text: &str,
    ctx: &Context,
    entry: &str,
    prepend: bool,
    empty_lines: u8,
) -> String {
    let mut lines: Vec<String> = file_text.split('\n').map(str::to_string).collect();
    let path = datetree_path(ctx);
    let mut parent: Option<usize> = None;
    for (level_idx, title) in path.iter().enumerate() {
        let level = ahead(level_idx, 1);
        let found = find_child_headline(&lines, parent, level, title);
        parent =
            Some(found.unwrap_or_else(|| create_child_headline(&mut lines, parent, level, title)));
    }
    // The loop always sets `parent` (three levels), so the fallback is unreachable.
    let day_idx = parent.unwrap_or(0);
    let entry_lines: Vec<String> = entry.split('\n').map(str::to_string).collect();
    let bumped = bump_stars(&entry_lines, 3);
    let at = if prepend {
        child_insert_point(&lines, day_idx)
    } else {
        subtree_end(&lines, day_idx, 3)
    };
    splice(&mut lines, at, bumped, empty_lines);
    lines.join("\n")
}

// ----- Built-in templates ---------------------------------------------------

pub use vix_settings::default_capture_templates as defaults;

#[cfg(test)]
#[path = "strip_tags_tests.rs"]
mod strip_tags_tests;
#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Context {
        Context {
            year: 2026,
            month: 7,
            day: 22,
            hour: 14,
            minute: 30,
            weekday: "Wed".to_string(),
            annotation: "[[file:foo.org::5][foo.org:5]]".to_string(),
            initial: "selected text".to_string(),
            file_name: "foo.org".to_string(),
            file_path: "/tmp/foo.org".to_string(),
            clipboard: "clip".to_string(),
        }
    }

    #[test]
    fn target_parse_covers_every_shape() {
        assert_eq!(Target::parse("cursor"), Target::Cursor);
        assert_eq!(Target::parse(""), Target::Cursor);
        assert_eq!(
            Target::parse("id:abc-123"),
            Target::Id("abc-123".to_string())
        );
        assert_eq!(
            Target::parse("file:journal.org"),
            Target::File("journal.org".to_string())
        );
        assert_eq!(
            Target::parse("file+headline:work.org#Inbox"),
            Target::FileHeadline("work.org".to_string(), "Inbox".to_string())
        );
        assert_eq!(
            Target::parse("file+datetree:journal.org"),
            Target::FileDatetree("journal.org".to_string())
        );
    }

    #[test]
    fn extract_prompts_reads_label_and_default_in_order() {
        let prompts = extract_prompts("* %^{Name} likes %^{Food|pizza}");
        assert_eq!(
            prompts,
            vec![
                FieldPrompt {
                    label: "Name".to_string(),
                    default: String::new(),
                    choices: vec![]
                },
                FieldPrompt {
                    label: "Food".to_string(),
                    default: "pizza".to_string(),
                    choices: vec!["pizza".to_string()],
                },
            ]
        );
    }

    #[test]
    fn extract_prompts_reads_the_full_pipe_delimited_choice_list() {
        // The org-priority capture idiom: default "0", full candidate list 0-9.
        let prompts = extract_prompts("[#%^{Priority|0|0|1|2|3|4|5|6|7|8|9}]");
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].label, "Priority");
        assert_eq!(prompts[0].default, "0");
        assert_eq!(
            prompts[0].choices,
            vec!["0", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        );
    }

    #[test]
    fn wants_tags_detects_lowercase_and_uppercase() {
        assert!(wants_tags("* Task %^g"));
        assert!(wants_tags("* Task %^G"));
        assert!(!wants_tags("* Task %^{Tag}"));
    }

    #[test]
    fn expand_substitutes_answers_in_order() {
        let answers = vec!["Alice".to_string(), "pizza".to_string()];
        let e = expand("* %^{Name} likes %^{Food}", &answers, None, &ctx());
        assert_eq!(e.text, "* Alice likes pizza");
        assert_eq!(e.cursor_offset, None);
    }

    #[test]
    fn expand_handles_timestamps_and_annotation_and_percent_escape() {
        let e = expand("%t / %u / %a / 100%%", &[], None, &ctx());
        assert_eq!(
            e.text,
            "<2026-07-22 Wed> / [2026-07-22 Wed] / [[file:foo.org::5][foo.org:5]] / 100%"
        );
    }

    #[test]
    fn expand_handles_time_variants_and_custom_format() {
        let e = expand("%T %U %<%Y/%m/%d>", &[], None, &ctx());
        assert_eq!(
            e.text,
            "<2026-07-22 Wed 14:30> [2026-07-22 Wed 14:30] 2026/07/22"
        );
    }

    #[test]
    fn expand_records_cursor_marker_offset_and_drops_it() {
        let e = expand("* TODO %?", &[], None, &ctx());
        assert_eq!(e.text, "* TODO ");
        assert_eq!(e.cursor_offset, Some(7));
    }

    #[test]
    fn expand_fills_tags_and_file_and_clipboard_placeholders() {
        let e = expand(
            "* Task %^g\n  %f %F %c %i",
            &[],
            Some(":work:urgent:"),
            &ctx(),
        );
        assert_eq!(
            e.text,
            "* Task :work:urgent:\n  foo.org /tmp/foo.org clip selected text"
        );
    }

    #[test]
    fn preview_shows_answered_current_and_pending_fields_distinctly() {
        let template = "* %^{Name}\n  :EMAIL: %^{Email}\n  :PHONE: %^{Phone}";
        let prompts = extract_prompts(template);
        // Nothing answered yet; "Name" is the field about to be asked.
        let p = preview(template, &prompts, &[], Some(0), None, false, &ctx());
        assert_eq!(
            p,
            "* \u{2039}Name\u{203a}\n  :EMAIL: [Email]\n  :PHONE: [Phone]"
        );
        // "Name" answered, now on "Email".
        let answers = vec!["Alice".to_string()];
        let p = preview(template, &prompts, &answers, Some(1), None, false, &ctx());
        assert_eq!(
            p,
            "* Alice\n  :EMAIL: \u{2039}Email\u{203a}\n  :PHONE: [Phone]"
        );
    }

    #[test]
    fn preview_shows_tags_placeholder_only_when_template_wants_tags() {
        let e = preview("* Task %^g", &[], &[], None, None, true, &ctx());
        assert_eq!(e, "* Task \u{2039}Tags\u{203a}");
        let e = preview("* Task %^g", &[], &[], None, Some(":work:"), false, &ctx());
        assert_eq!(e, "* Task :work:");
        let e = preview("* Task", &[], &[], None, None, false, &ctx());
        assert_eq!(e, "* Task", "no %^g in the template, no [Tags] placeholder");
    }

    #[test]
    fn preview_still_expands_static_placeholders_immediately() {
        let e = preview(
            "%t %^{Name}",
            &extract_prompts("%t %^{Name}"),
            &[],
            Some(0),
            None,
            false,
            &ctx(),
        );
        assert_eq!(e, "<2026-07-22 Wed> \u{2039}Name\u{203a}");
    }

    #[test]
    fn wrap_entry_adds_marker_only_when_missing() {
        assert_eq!(wrap_entry(EntryType::Entry, "Buy milk"), "* Buy milk");
        assert_eq!(wrap_entry(EntryType::Entry, "* Buy milk"), "* Buy milk");
        assert_eq!(wrap_entry(EntryType::Item, "Buy milk"), "- Buy milk");
        assert_eq!(
            wrap_entry(EntryType::CheckItem, "Buy milk"),
            "- [ ] Buy milk"
        );
        assert_eq!(wrap_entry(EntryType::TableLine, "a | b"), "| a | b |");
        assert_eq!(wrap_entry(EntryType::Plain, "raw text"), "raw text");
    }

    #[test]
    fn insert_top_level_appends_and_prepends() {
        let file = "#+title: Notes\n\n* Existing\n";
        let appended = insert_top_level(file, "* New", false, 0);
        assert!(appended.ends_with("* Existing\n\n* New"));
        let prepended = insert_top_level(file, "* New", true, 0);
        assert!(prepended.starts_with("#+title: Notes\n\n* New"));
        assert!(prepended.contains("* Existing"));
    }

    #[test]
    fn insert_top_level_pads_with_empty_lines() {
        let out = insert_top_level("* Existing", "* New", false, 1);
        assert_eq!(out, "* Existing\n\n* New\n");
    }

    #[test]
    fn insert_under_headline_finds_existing_and_bumps_level() {
        let file = "* Inbox\n** Old child\n* Other\n";
        let out = insert_under_headline(file, "Inbox", "* New task", false, 0);
        assert_eq!(out, "* Inbox\n** Old child\n** New task\n* Other\n");
    }

    #[test]
    fn insert_under_headline_prepends_after_existing_children_start() {
        let file = "* Inbox\n** Old child\n* Other\n";
        let out = insert_under_headline(file, "Inbox", "* New task", true, 0);
        assert_eq!(out, "* Inbox\n** New task\n** Old child\n* Other\n");
    }

    #[test]
    fn insert_under_headline_creates_missing_headline() {
        let file = "* Existing\n";
        let out = insert_under_headline(file, "Inbox", "* New task", false, 0);
        assert_eq!(out, "* Existing\n\n* Inbox\n** New task");
    }

    #[test]
    fn insert_under_id_finds_owning_headline() {
        let file = "* Project\n  :PROPERTIES:\n  :ID: abc\n  :END:\n** Existing\n* Other\n";
        let out = insert_under_id(file, "abc", "* New task", false, 0).unwrap();
        assert_eq!(
            out,
            "* Project\n  :PROPERTIES:\n  :ID: abc\n  :END:\n** Existing\n** New task\n* Other\n"
        );
    }

    #[test]
    fn insert_under_id_missing_id_returns_none() {
        assert_eq!(
            insert_under_id("* Project\n", "abc", "* New task", false, 0),
            None
        );
    }

    #[test]
    fn insert_under_id_at_file_level_appends_to_whole_file() {
        let file = ":PROPERTIES:\n:ID: root\n:END:\n#+title: Node\n\nSome text.\n";
        let out = insert_under_id(file, "root", "* New task", false, 0).unwrap();
        assert!(out.ends_with("Some text.\n\n* New task"));
    }

    #[test]
    fn datetree_path_builds_year_month_day_titles() {
        let path = datetree_path(&ctx());
        assert_eq!(path, ["2026", "2026-07 July", "2026-07-22 Wed"]);
    }

    #[test]
    fn insert_datetree_creates_full_chain_then_reuses_it() {
        let out = insert_datetree("", &ctx(), "* Entry one", false, 0);
        assert_eq!(
            out,
            "* 2026\n** 2026-07 July\n*** 2026-07-22 Wed\n**** Entry one"
        );
        let out2 = insert_datetree(&out, &ctx(), "* Entry two", false, 0);
        assert_eq!(
            out2,
            "* 2026\n** 2026-07 July\n*** 2026-07-22 Wed\n**** Entry one\n**** Entry two"
        );
    }

    #[test]
    fn defaults_seed_five_built_in_templates_with_distinct_keys() {
        let templates = defaults();
        assert_eq!(templates.len(), 5);
        let keys: Vec<&str> = templates.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, vec!["a", "t", "b", "n", "c"]);
        for t in &templates {
            assert_eq!(Target::parse(&t.target), Target::Cursor);
        }
    }
}
