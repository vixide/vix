//! A fixed editing session (T1024): a 10,000-line Unicode source file and a
//! trace of typing, deleting, multi-caret edits, paste, undo, redo, fold,
//! unfold and diagnostics, with a plain `String` model of what the editor
//! should hold after each step. Shared by `benches/session_replay.rs` (the
//! timing) and `tests/session_replay.rs` (the check), so the bench times
//! exactly the trace the test checks.
//!
//! Every step starts from one caret at a known place and seals the undo
//! step first, so each step is its own undo step, as a user's separate
//! actions are. Folds are made only in phases whose edits keep the line
//! count, so the model holds whether or not folds follow edits (T1021).

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "the bench and the test each use part of it, and a broken fixture fails loudly"
)]

use ratatui_core::style::Color;
use std::fmt::Write as _;
use vix_editor_core::editor::Editor;

/// Lines in the replayed file.
pub const LINES: usize = 10_000;
/// Rounds of the trace; each round is one cycle of every kind of step.
pub const ROUNDS: usize = 40;

/// One user action.
#[derive(Debug, Clone)]
pub enum Step {
    /// Put the caret at `at` and type `text`.
    Type { at: usize, text: String },
    /// Put the caret at `at` and press Backspace `n` times.
    Backspace { at: usize, n: usize },
    /// Carets at every `at` (sorted, distinct), then type `text` at all.
    MultiType { at: Vec<usize>, text: String },
    /// Put the caret at `at` (a line start) and paste `text`.
    Paste { at: usize, text: String },
    /// Undo the last step.
    Undo,
    /// Redo the last undone step.
    Redo,
    /// Fold lines `start..=end`.
    Fold { start: usize, end: usize },
    /// Unfold the fold starting at `start`.
    Unfold { start: usize },
    /// Replace the diagnostics with `n` underlines.
    Diagnostics { n: usize },
}

/// A deterministic pseudo-random sequence (a 64-bit LCG), so the trace is
/// the same on every run and machine.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % n.max(1)
    }
}

/// Words typed and pasted: ASCII, accented Latin, Greek, CJK and an emoji,
/// each character one code point and one grapheme.
const WORDS: [&str; 8] = ["let", "café", "naïve", "λόγος", "数据", "🦀", "größe", "ok"];

/// The file: unindented comment lines every fourth line (paste targets),
/// indented code lines with mixed scripts between them.
#[must_use]
pub fn source() -> String {
    let mut out = String::with_capacity(LINES * 40);
    for i in 0..LINES {
        let w = WORDS[i % WORDS.len()];
        if i % 4 == 0 {
            writeln!(out, "// {i} {w} — überprüfung").unwrap();
        } else {
            writeln!(out, "    let v_{i} = \"{w} 文字 ✓\";").unwrap();
        }
    }
    out
}

/// What the editor should hold: the text as chars, the redo and undo
/// stacks of whole texts, the folds and the diagnostic count, and the carets
/// when the last step makes them known (`None` after an undo or redo).
#[derive(Debug, Clone)]
pub struct Model {
    pub text: Vec<char>,
    undo: Vec<Vec<char>>,
    redo: Vec<Vec<char>>,
    pub folds: Vec<(usize, usize)>,
    pub diagnostics: usize,
    pub carets: Option<Vec<usize>>,
}

impl Model {
    /// The model of a freshly opened `text`.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            text: text.chars().collect(),
            undo: Vec::new(),
            redo: Vec::new(),
            folds: Vec::new(),
            diagnostics: 0,
            carets: None,
        }
    }

    /// The text as a `String`.
    #[must_use]
    pub fn string(&self) -> String {
        self.text.iter().collect()
    }

    fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        let mut seen = 0;
        for (i, &c) in self.text.iter().enumerate() {
            if c == '\n' {
                seen += 1;
                if seen == line {
                    return i + 1;
                }
            }
        }
        self.text.len()
    }

    /// The char offset just before line `line`'s newline.
    fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        self.text[start..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(self.text.len(), |p| start + p)
    }

    fn lines(&self) -> usize {
        self.text.iter().filter(|&&c| c == '\n').count()
    }

    fn edit(&mut self) {
        self.undo.push(self.text.clone());
        self.redo.clear();
    }

    /// Apply one step to the model.
    pub fn apply(&mut self, step: &Step) {
        match step {
            Step::Type { at, text } | Step::Paste { at, text } => {
                self.edit();
                let typed: Vec<char> = text.chars().collect();
                self.text.splice(at..at, typed.iter().copied());
                self.carets = Some(vec![at + typed.len()]);
            }
            Step::Backspace { at, n } => {
                self.edit();
                self.text.drain(at - n..*at);
                self.carets = Some(vec![at - n]);
            }
            Step::MultiType { at, text } => {
                self.edit();
                let typed: Vec<char> = text.chars().collect();
                let mut carets = Vec::with_capacity(at.len());
                for (i, &p) in at.iter().enumerate().rev() {
                    self.text.splice(p..p, typed.iter().copied());
                    carets.push(p + typed.len() * (i + 1));
                }
                carets.sort_unstable();
                self.carets = Some(carets);
            }
            Step::Undo => {
                let back = self.undo.pop().expect("the trace undoes only what it did");
                self.redo.push(std::mem::replace(&mut self.text, back));
                self.carets = None;
            }
            Step::Redo => {
                let fwd = self
                    .redo
                    .pop()
                    .expect("the trace redoes only what it undid");
                self.undo.push(std::mem::replace(&mut self.text, fwd));
                self.carets = None;
            }
            Step::Fold { start, end } => self.folds.push((*start, *end)),
            Step::Unfold { start } => self.folds.retain(|f| f.0 != *start),
            Step::Diagnostics { n } => self.diagnostics = *n,
        }
    }
}

/// The trace, built against the model so every position is valid when its
/// step runs. Each round: type then delete part of it, a multi-caret edit,
/// a paste, two undos and a redo; then, with the line count fixed, three
/// folds, same-line typing, diagnostics and the folds' removal. The last
/// round leaves two folds in place, and the trace ends on a typed word, so
/// the caret is known at the end.
#[must_use]
pub fn trace(text: &str) -> Vec<Step> {
    let mut rng = Lcg(1024);
    let mut model = Model::new(text);
    let mut steps = Vec::new();
    let mut push = |model: &mut Model, step: Step| {
        model.apply(&step);
        steps.push(step);
    };
    for round in 0..ROUNDS {
        let lines = model.lines();
        // Type at a line's end, then take back part of it.
        let line = rng.below(lines);
        let at = model.line_end(line);
        let word = WORDS[rng.below(WORDS.len())];
        let typed = format!("_{word}{round}");
        let n = typed.chars().count();
        push(&mut model, Step::Type { at, text: typed });
        push(
            &mut model,
            Step::Backspace {
                at: at + n,
                n: 1 + rng.below(n - 1),
            },
        );
        // Carets at the ends of five lines, a word typed at each.
        let mut at: Vec<usize> = (0..5).map(|_| model.line_end(rng.below(lines))).collect();
        at.sort_unstable();
        at.dedup();
        push(
            &mut model,
            Step::MultiType {
                at,
                text: format!(" /*{}*/", WORDS[round % WORDS.len()]),
            },
        );
        // Paste two lines at the start of an unindented line.
        let line = rng.below(lines / 4) * 4;
        let at = model.line_start(line);
        let w = WORDS[rng.below(WORDS.len())];
        push(
            &mut model,
            Step::Paste {
                at,
                text: format!("// pasted {w}\nlet p{round} = \"{w}\";\n"),
            },
        );
        push(&mut model, Step::Undo);
        push(&mut model, Step::Undo);
        push(&mut model, Step::Redo);
        // A phase with the line count fixed: fold, type, mark, unfold.
        let lines = model.lines();
        let mut starts: Vec<usize> = (0..3)
            .map(|i| (lines / 3) * i + rng.below(lines / 3 - 50))
            .collect();
        starts.sort_unstable();
        for &start in &starts {
            push(
                &mut model,
                Step::Fold {
                    start,
                    end: start + 5 + rng.below(40),
                },
            );
        }
        for _ in 0..3 {
            let at = model.line_end(rng.below(lines));
            push(
                &mut model,
                Step::Type {
                    at,
                    text: WORDS[rng.below(WORDS.len())].to_string(),
                },
            );
        }
        push(
            &mut model,
            Step::Diagnostics {
                n: 50 + rng.below(200),
            },
        );
        let keep = if round + 1 == ROUNDS { 1 } else { 3 };
        for &start in &starts[..keep] {
            push(&mut model, Step::Unfold { start });
        }
    }
    let at = model.line_end(7);
    push(
        &mut model,
        Step::Type {
            at,
            text: "end".to_string(),
        },
    );
    steps
}

/// The editor at the start of the session, with typing never split by a
/// pause (so a slow machine replays the same undo steps as a fast one).
#[must_use]
pub fn open(text: &str) -> Editor {
    vix_editor_core::code::set_default_undo_pause(std::time::Duration::from_secs(3600));
    Editor::new("text", text, Vec::new()).expect("a plain-text editor opens")
}

/// Play one step on the editor.
pub fn play(ed: &mut Editor, step: &Step) {
    ed.code_mut().seal_undo_step();
    match step {
        Step::Type { at, text } => {
            ed.clear_carets();
            ed.set_cursor(*at);
            ed.insert_str_action(text);
        }
        Step::Backspace { at, n } => {
            ed.clear_carets();
            ed.set_cursor(*at);
            for _ in 0..*n {
                ed.backspace();
            }
        }
        Step::MultiType { at, text } => {
            ed.clear_carets();
            ed.set_cursor(at[0]);
            for &p in &at[1..] {
                ed.add_caret_at(p);
            }
            ed.multi_insert(text);
        }
        Step::Paste { at, text } => {
            ed.clear_carets();
            ed.set_cursor(*at);
            ed.paste_text(text);
        }
        Step::Undo => ed.undo(),
        Step::Redo => ed.redo(),
        Step::Fold { start, end } => {
            ed.toggle_manual_fold(*start, *end);
        }
        Step::Unfold { start } => {
            ed.unfold(*start);
        }
        Step::Diagnostics { n } => {
            let len = ed.code_ref().len_chars();
            let marks = (0..*n)
                .map(|i| {
                    let start = (i * 7919) % len.saturating_sub(4).max(1);
                    (start, start + 3, Color::Red)
                })
                .collect();
            ed.set_diagnostic_marks(marks);
        }
    }
}

/// The differences between the editor and the model, empty when they agree:
/// the text always, the carets when the model knows them, the folds as the
/// lines they hide, and the diagnostic count.
#[must_use]
pub fn differences(ed: &Editor, model: &Model) -> Vec<String> {
    let mut out = Vec::new();
    let text = ed.get_content();
    if text != model.string() {
        let at = text
            .chars()
            .zip(model.text.iter())
            .take_while(|(a, b)| a == *b)
            .count();
        out.push(format!(
            "text differs from char {at} (editor {} chars, model {})",
            text.chars().count(),
            model.text.len()
        ));
    }
    if let Some(want) = &model.carets {
        let mut got = ed.caret_positions();
        got.sort_unstable();
        if &got != want {
            out.push(format!("carets {got:?}, model {want:?}"));
        }
    }
    let lines = text.lines().count();
    let hidden = |line: usize| model.folds.iter().any(|&(s, e)| s < line && line <= e);
    if let Some(line) = (0..lines).find(|&l| ed.is_line_hidden(l) != hidden(l)) {
        out.push(format!(
            "line {line}: hidden {} in the editor, {} in the model",
            ed.is_line_hidden(line),
            hidden(line)
        ));
    }
    let marks = ed.diagnostic_marks().map_or(0, Vec::len);
    if marks != model.diagnostics {
        out.push(format!("{marks} diagnostics, model {}", model.diagnostics));
    }
    out
}
