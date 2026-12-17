//! The script language of a scripted session (T1037; `spec/test`,
//! "Scripted sessions"): one command per line, parsed into [`Script`]
//! before anything runs, so a typo fails at once with its line number rather
//! than halfway through a session.
//!
//! ```text
//! # a comment; blank lines are skipped
//! key ctrl+p              # not a comment: `#` starts one only at the line's start
//! key esc enter           # several keys, one frame after each
//! type "hello, world\n"   # quoted: escapes, leading and trailing spaces kept
//! type plain text         # bare: the rest of the line, trailing blanks trimmed
//! action file.save        # an App action id
//! wait-for Saved timeout=2000
//! screenshot shots/after-save.txt
//! state shots/after-save.json
//! assert-file notes.txt "hello, world\n"
//! assert-file notes.txt @expected.txt
//! quit
//! ```
//!
//! The parser knows nothing about the App: a key is a [`vix_input::KeyEvent`]
//! and an action an id, so every front end plays the same scripts.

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

use std::fmt::{self, Write as _};
use std::path::PathBuf;
use std::time::Duration;

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// How long `wait-for` waits when the line gives no `timeout=MS`.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(5000);

/// A parsed script: its steps, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    /// One step per command line.
    pub steps: Vec<Step>,
}

/// One command and the 1-based line it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The line number, counting from 1.
    pub line: usize,
    /// What to do.
    pub command: Command,
}

/// One command of the script language.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// `key COMBO…` (or `keys`): press each key, with a frame after each.
    Keys(Vec<KeyEvent>),
    /// `type TEXT`: type each character; `\n` is Enter, `\t` Tab, ESC Esc.
    Type(String),
    /// `action ID`: run the App action with that id.
    Action(String),
    /// `wait-for TEXT [timeout=MS]`: until the screen shows `TEXT`.
    WaitFor {
        /// The text to find on one row of the screen.
        text: String,
        /// The longest wait before the step fails.
        timeout: Duration,
    },
    /// `screenshot PATH`: write the screen's text.
    Screenshot(PathBuf),
    /// `state PATH`: write the App's state as JSON.
    State(PathBuf),
    /// `assert-file PATH EXPECTED`: compare a file's bytes.
    AssertFile {
        /// The file to read.
        path: PathBuf,
        /// What it must hold.
        expected: Expected,
    },
    /// `quit`: quit the App as the user would; nothing may follow.
    Quit,
}

/// What `assert-file` expects a file to hold.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Expected {
    /// These bytes (a quoted string, `\xNN` for any byte).
    Bytes(Vec<u8>),
    /// The same bytes as this file (`@FILE`).
    SameAs(PathBuf),
}

/// A line that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The 1-based line.
    pub line: usize,
    /// What is wrong with it.
    pub kind: ParseErrorKind,
}

/// What is wrong with a line.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseErrorKind {
    /// The first word is not a command.
    UnknownCommand(String),
    /// The command needs an argument and has none.
    MissingArgument(String),
    /// Text after the command's last argument.
    UnexpectedArgument(String),
    /// A key name or modifier that is not known.
    UnknownKey(String),
    /// A quoted argument without its closing quote.
    UnterminatedQuote,
    /// An escape that is not known, or bytes that are not text.
    BadEscape(String),
    /// A `timeout=` that is not a whole number of milliseconds.
    BadTimeout(String),
    /// A line after `quit`.
    AfterQuit,
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::UnknownCommand(c) => t!("msg.script_unknown_command", command = c),
            Self::MissingArgument(c) => t!("msg.script_missing_argument", command = c),
            Self::UnexpectedArgument(t) => t!("msg.script_unexpected_argument", text = t),
            Self::UnknownKey(k) => t!("msg.script_unknown_key", key = k),
            Self::UnterminatedQuote => t!("msg.script_unterminated_quote"),
            Self::BadEscape(e) => t!("msg.script_bad_escape", escape = e),
            Self::BadTimeout(v) => t!("msg.script_bad_timeout", value = v),
            Self::AfterQuit => t!("msg.script_after_quit"),
        };
        f.write_str(&text)
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.line, self.kind)
    }
}

impl std::error::Error for ParseError {}

/// Parse a whole script.
///
/// # Errors
///
/// The first line that does not parse.
pub fn parse(text: &str) -> Result<Script, ParseError> {
    let mut steps = Vec::new();
    let mut quit = false;
    for (index, raw) in text.lines().enumerate() {
        let line = index.saturating_add(1);
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if quit {
            return Err(ParseError {
                line,
                kind: ParseErrorKind::AfterQuit,
            });
        }
        let command = parse_line(trimmed).map_err(|kind| ParseError { line, kind })?;
        quit = command == Command::Quit;
        steps.push(Step { line, command });
    }
    Ok(Script { steps })
}

/// Parse one trimmed, non-comment line.
fn parse_line(line: &str) -> Result<Command, ParseErrorKind> {
    let (name, rest) = line
        .split_once(char::is_whitespace)
        .map_or((line, ""), |(n, r)| (n, r.trim()));
    let needs = |rest: &str| {
        if rest.is_empty() {
            Err(ParseErrorKind::MissingArgument(name.to_string()))
        } else {
            Ok(())
        }
    };
    match name {
        "key" | "keys" => {
            needs(rest)?;
            rest.split_whitespace()
                .map(parse_key)
                .collect::<Result<Vec<_>, _>>()
                .map(Command::Keys)
        }
        "type" => {
            needs(rest)?;
            text_to_end(rest).map(Command::Type)
        }
        "action" => {
            needs(rest)?;
            let (id, after) = word(rest);
            no_more(after)?;
            Ok(Command::Action(id.to_string()))
        }
        "wait-for" => {
            needs(rest)?;
            parse_wait_for(rest)
        }
        "screenshot" | "state" => {
            needs(rest)?;
            let (path, after) = path_arg(rest)?;
            no_more(after)?;
            Ok(if name == "state" {
                Command::State(path)
            } else {
                Command::Screenshot(path)
            })
        }
        "assert-file" => {
            needs(rest)?;
            let (path, after) = path_arg(rest)?;
            needs(after)?;
            let expected = if let Some(other) = after.strip_prefix('@') {
                let (other, tail) = path_arg(other)?;
                no_more(tail)?;
                Expected::SameAs(other)
            } else {
                let (bytes, tail) = quoted(after)?;
                no_more(tail)?;
                Expected::Bytes(bytes)
            };
            Ok(Command::AssertFile { path, expected })
        }
        "quit" => {
            no_more(rest)?;
            Ok(Command::Quit)
        }
        _ => Err(ParseErrorKind::UnknownCommand(name.to_string())),
    }
}

/// `wait-for`'s text (quoted, or bare up to an optional `timeout=MS`) and
/// timeout.
fn parse_wait_for(rest: &str) -> Result<Command, ParseErrorKind> {
    let (text, after) = if rest.starts_with('"') {
        let (bytes, after) = quoted(rest)?;
        (utf8(bytes)?, after)
    } else {
        match rest.rsplit_once(char::is_whitespace) {
            Some((head, last)) if last.starts_with("timeout=") => (head.trim().to_string(), last),
            _ if rest.starts_with("timeout=") => {
                return Err(ParseErrorKind::MissingArgument("wait-for".to_string()));
            }
            _ => (rest.to_string(), ""),
        }
    };
    let timeout = match after.trim() {
        "" => DEFAULT_TIMEOUT,
        option => {
            let value = option
                .strip_prefix("timeout=")
                .ok_or_else(|| ParseErrorKind::UnexpectedArgument(option.to_string()))?;
            value
                .parse::<u64>()
                .map(Duration::from_millis)
                .map_err(|_| ParseErrorKind::BadTimeout(value.to_string()))?
        }
    };
    if text.is_empty() {
        return Err(ParseErrorKind::MissingArgument("wait-for".to_string()));
    }
    Ok(Command::WaitFor { text, timeout })
}

/// Fail when anything is left after the last argument.
fn no_more(rest: &str) -> Result<(), ParseErrorKind> {
    let rest = rest.trim();
    if rest.is_empty() {
        Ok(())
    } else {
        Err(ParseErrorKind::UnexpectedArgument(rest.to_string()))
    }
}

/// The first whitespace-separated word and what follows it.
fn word(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace)
        .map_or((text, ""), |(w, r)| (w, r.trim_start()))
}

/// A path: quoted, or one bare word.
fn path_arg(text: &str) -> Result<(PathBuf, &str), ParseErrorKind> {
    if text.starts_with('"') {
        let (bytes, rest) = quoted(text)?;
        Ok((PathBuf::from(utf8(bytes)?), rest))
    } else {
        let (w, rest) = word(text);
        Ok((PathBuf::from(w), rest))
    }
}

/// A text argument that runs to the end of the line: quoted, or the bare
/// rest of the line.
fn text_to_end(text: &str) -> Result<String, ParseErrorKind> {
    if text.starts_with('"') {
        let (bytes, rest) = quoted(text)?;
        no_more(rest)?;
        utf8(bytes)
    } else {
        Ok(text.to_string())
    }
}

/// Bytes that must be text.
fn utf8(bytes: Vec<u8>) -> Result<String, ParseErrorKind> {
    String::from_utf8(bytes).map_err(|e| {
        let mut shown = String::new();
        for b in e.as_bytes() {
            let _ = write!(shown, "\\x{b:02x}");
        }
        ParseErrorKind::BadEscape(shown)
    })
}

/// A double-quoted string at the start of `text` (which starts with `"`):
/// its bytes, escapes resolved, and what follows the closing quote.
/// Escapes: `\\` `\"` `\n` `\t` `\r` `\e` (ESC), `\xNN` (one byte) and
/// `\u{HEX}` (one character).
fn quoted(text: &str) -> Result<(Vec<u8>, &str), ParseErrorKind> {
    let body = text
        .strip_prefix('"')
        .ok_or(ParseErrorKind::UnterminatedQuote)?;
    let mut out = Vec::new();
    let mut chars = body.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => {
                let rest = body.get(at.saturating_add(1)..).unwrap_or("");
                return Ok((out, rest.trim_start()));
            }
            '\\' => {
                let (_, e) = chars.next().ok_or(ParseErrorKind::UnterminatedQuote)?;
                match e {
                    '\\' | '"' => push_char(&mut out, e),
                    'n' => out.push(b'\n'),
                    't' => out.push(b'\t'),
                    'r' => out.push(b'\r'),
                    'e' => out.push(0x1b),
                    'x' => {
                        let hex: String = chars.by_ref().take(2).map(|(_, h)| h).collect();
                        let byte = u8::from_str_radix(&hex, 16)
                            .ok()
                            .filter(|_| hex.len() == 2)
                            .ok_or_else(|| ParseErrorKind::BadEscape(format!("\\x{hex}")))?;
                        out.push(byte);
                    }
                    'u' => {
                        let mut hex = String::new();
                        let open = chars.next().map(|(_, o)| o);
                        for (_, h) in chars.by_ref() {
                            if h == '}' {
                                break;
                            }
                            hex.push(h);
                        }
                        let ch = (open == Some('{'))
                            .then(|| u32::from_str_radix(&hex, 16).ok())
                            .flatten()
                            .and_then(char::from_u32)
                            .ok_or_else(|| ParseErrorKind::BadEscape(format!("\\u{{{hex}}}")))?;
                        push_char(&mut out, ch);
                    }
                    other => return Err(ParseErrorKind::BadEscape(format!("\\{other}"))),
                }
            }
            other => push_char(&mut out, other),
        }
    }
    Err(ParseErrorKind::UnterminatedQuote)
}

/// Append `c`'s UTF-8 bytes.
fn push_char(out: &mut Vec<u8>, c: char) {
    let mut buf = [0_u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

/// One key combination: modifiers joined to a key by `+` (`ctrl+s`,
/// `ctrl+shift+p`, `alt+enter`, `ctrl++`). Names are case-insensitive;
/// a single character keeps its case, an upper-case letter adding Shift as a
/// terminal reports it.
///
/// # Errors
///
/// [`ParseErrorKind::UnknownKey`] for a name or modifier that is not known.
pub fn parse_key(combo: &str) -> Result<KeyEvent, ParseErrorKind> {
    let unknown = || ParseErrorKind::UnknownKey(combo.to_string());
    let (mods, key) = if combo == "+" {
        ("", "+")
    } else if let Some(mods) = combo.strip_suffix("++") {
        (mods, "+")
    } else {
        combo.rsplit_once('+').unwrap_or(("", combo))
    };
    let mut modifiers = KeyModifiers::NONE;
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        modifiers |= match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "c" => KeyModifiers::CONTROL,
            "alt" | "option" | "opt" | "m" => KeyModifiers::ALT,
            "shift" | "s" => KeyModifiers::SHIFT,
            "super" | "cmd" | "command" | "win" => KeyModifiers::SUPER,
            "meta" => KeyModifiers::META,
            "hyper" => KeyModifiers::HYPER,
            _ => return Err(unknown()),
        };
    }
    let mut chars = key.chars();
    let code = match (chars.next(), chars.next()) {
        (Some(c), None) => {
            if c.is_uppercase() {
                modifiers |= KeyModifiers::SHIFT;
            }
            if modifiers.contains(KeyModifiers::SHIFT) && c.is_ascii_lowercase() {
                KeyCode::Char(c.to_ascii_uppercase())
            } else {
                KeyCode::Char(c)
            }
        }
        _ => named_key(&key.to_ascii_lowercase()).ok_or_else(unknown)?,
    };
    Ok(KeyEvent::new(code, modifiers))
}

/// The key a name (in lower case) stands for.
fn named_key(name: &str) -> Option<KeyCode> {
    Some(match name {
        "enter" | "return" | "ret" => KeyCode::Enter,
        "esc" | "escape" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" | "bs" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" | "ins" => KeyCode::Insert,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" | "pgup" => KeyCode::PageUp,
        "pagedown" | "pgdn" => KeyCode::PageDown,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "space" | "spc" => KeyCode::Char(' '),
        "plus" => KeyCode::Char('+'),
        "hash" => KeyCode::Char('#'),
        "quote" => KeyCode::Char('"'),
        f => {
            let n = f.strip_prefix('f')?.parse::<u8>().ok()?;
            if (1..=24).contains(&n) {
                KeyCode::F(n)
            } else {
                return None;
            }
        }
    })
}

/// The key presses that type `text`: a character each, `\n` as Enter,
/// `\t` as Tab, ESC as Esc, and an upper-case letter with Shift (as a
/// terminal reports it).
#[must_use]
pub fn keys_for_text(text: &str) -> Vec<KeyEvent> {
    text.chars()
        .filter(|c| *c != '\r')
        .map(|c| match c {
            '\n' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            '\t' => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            '\u{1b}' => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            c if c.is_uppercase() => KeyEvent::new(KeyCode::Char(c), KeyModifiers::SHIFT),
            c => KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Command {
        let script = parse(line).unwrap();
        assert_eq!(script.steps.len(), 1, "{line}");
        script.steps.into_iter().next().unwrap().command
    }

    fn err(text: &str) -> ParseError {
        parse(text).unwrap_err()
    }

    fn k(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    #[test]
    fn comments_and_blank_lines_are_skipped_and_lines_keep_their_numbers() {
        let s = parse("# heading\n\n   \n  # indented\naction file.save\nquit\n").unwrap();
        let lines: Vec<usize> = s.steps.iter().map(|s| s.line).collect();
        assert_eq!(lines, [5, 6]);
        assert_eq!(parse("").unwrap(), Script::default());
    }

    #[test]
    fn every_command_parses() {
        assert_eq!(
            one("key ctrl+p enter"),
            Command::Keys(vec![
                k(KeyCode::Char('p'), KeyModifiers::CONTROL),
                k(KeyCode::Enter, KeyModifiers::NONE)
            ])
        );
        assert_eq!(
            one("keys esc"),
            Command::Keys(vec![k(KeyCode::Esc, KeyModifiers::NONE)])
        );
        assert_eq!(
            one("type hello world  "),
            Command::Type("hello world".into())
        );
        assert_eq!(one("action file.save"), Command::Action("file.save".into()));
        assert_eq!(
            one("wait-for Saved notes"),
            Command::WaitFor {
                text: "Saved notes".into(),
                timeout: DEFAULT_TIMEOUT
            }
        );
        assert_eq!(
            one("wait-for Saved timeout=250"),
            Command::WaitFor {
                text: "Saved".into(),
                timeout: Duration::from_millis(250)
            }
        );
        assert_eq!(
            one("wait-for \"  padded \" timeout=7"),
            Command::WaitFor {
                text: "  padded ".into(),
                timeout: Duration::from_millis(7)
            }
        );
        assert_eq!(
            one("screenshot out/a.txt"),
            Command::Screenshot("out/a.txt".into())
        );
        assert_eq!(
            one("state \"my state.json\""),
            Command::State("my state.json".into())
        );
        assert_eq!(
            one("assert-file a.txt \"hi\\n\\x00\""),
            Command::AssertFile {
                path: "a.txt".into(),
                expected: Expected::Bytes(b"hi\n\0".to_vec())
            }
        );
        assert_eq!(
            one("assert-file \"a b.txt\" @expected.txt"),
            Command::AssertFile {
                path: "a b.txt".into(),
                expected: Expected::SameAs("expected.txt".into())
            }
        );
        assert_eq!(one("quit"), Command::Quit);
    }

    #[test]
    fn quoting_keeps_spaces_and_resolves_escapes() {
        assert_eq!(one("type \"  two  \""), Command::Type("  two  ".into()));
        assert_eq!(
            one(r#"type "a\"b\\c\n\t\r\e\u{e9}\x41""#),
            Command::Type("a\"b\\c\n\t\r\u{1b}\u{e9}A".into())
        );
        assert_eq!(
            one("type say \"hi\""),
            Command::Type("say \"hi\"".into()),
            "bare keeps quotes"
        );
        assert_eq!(
            one("type # not a comment"),
            Command::Type("# not a comment".into())
        );
    }

    #[test]
    fn keys_cover_modifiers_names_case_and_plus() {
        let p = |c| parse_key(c).unwrap();
        assert_eq!(
            p("ctrl+shift+p"),
            k(
                KeyCode::Char('P'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )
        );
        assert_eq!(
            p("Ctrl+S"),
            k(
                KeyCode::Char('S'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )
        );
        assert_eq!(p("A"), k(KeyCode::Char('A'), KeyModifiers::SHIFT));
        assert_eq!(p("+"), k(KeyCode::Char('+'), KeyModifiers::NONE));
        assert_eq!(p("ctrl++"), k(KeyCode::Char('+'), KeyModifiers::CONTROL));
        assert_eq!(p("alt+ENTER"), k(KeyCode::Enter, KeyModifiers::ALT));
        assert_eq!(p("cmd+s"), k(KeyCode::Char('s'), KeyModifiers::SUPER));
        assert_eq!(p("f12"), k(KeyCode::F(12), KeyModifiers::NONE));
        assert_eq!(p("space"), k(KeyCode::Char(' '), KeyModifiers::NONE));
        for name in [
            "tab", "backtab", "bs", "del", "ins", "home", "end", "pgup", "pgdn", "up", "down",
            "left", "right", "plus", "hash", "quote", "meta+x", "hyper+x", "opt+x",
        ] {
            assert!(parse_key(name).is_ok(), "{name}");
        }
        for bad in ["f0", "f25", "fx", "nope", "ctrl+nope", "wat+x", "ctrl+"] {
            assert_eq!(
                parse_key(bad),
                Err(ParseErrorKind::UnknownKey(bad.into())),
                "{bad}"
            );
        }
    }

    #[test]
    fn typing_maps_newline_tab_escape_and_capitals_to_keys() {
        assert_eq!(
            keys_for_text("aB\n\t\u{1b}\r"),
            vec![
                k(KeyCode::Char('a'), KeyModifiers::NONE),
                k(KeyCode::Char('B'), KeyModifiers::SHIFT),
                k(KeyCode::Enter, KeyModifiers::NONE),
                k(KeyCode::Tab, KeyModifiers::NONE),
                k(KeyCode::Esc, KeyModifiers::NONE),
            ]
        );
    }

    #[test]
    fn errors_name_their_line() {
        let e = err("\n# c\nfrobnicate now");
        assert_eq!(e.line, 3);
        assert_eq!(e.kind, ParseErrorKind::UnknownCommand("frobnicate".into()));
        let cases: &[(&str, ParseErrorKind)] = &[
            ("key", ParseErrorKind::MissingArgument("key".into())),
            ("type", ParseErrorKind::MissingArgument("type".into())),
            ("action", ParseErrorKind::MissingArgument("action".into())),
            ("action a b", ParseErrorKind::UnexpectedArgument("b".into())),
            (
                "wait-for",
                ParseErrorKind::MissingArgument("wait-for".into()),
            ),
            (
                "wait-for timeout=5",
                ParseErrorKind::MissingArgument("wait-for".into()),
            ),
            (
                "wait-for x timeout=soon",
                ParseErrorKind::BadTimeout("soon".into()),
            ),
            (
                "wait-for \"x\" later",
                ParseErrorKind::UnexpectedArgument("later".into()),
            ),
            (
                "screenshot",
                ParseErrorKind::MissingArgument("screenshot".into()),
            ),
            ("state a b", ParseErrorKind::UnexpectedArgument("b".into())),
            (
                "assert-file a.txt",
                ParseErrorKind::MissingArgument("assert-file".into()),
            ),
            ("assert-file a.txt bare", ParseErrorKind::UnterminatedQuote),
            (
                "assert-file a.txt \"x\" y",
                ParseErrorKind::UnexpectedArgument("y".into()),
            ),
            (
                "assert-file a.txt @b c",
                ParseErrorKind::UnexpectedArgument("c".into()),
            ),
            ("type \"open", ParseErrorKind::UnterminatedQuote),
            ("type \"ends in \\", ParseErrorKind::UnterminatedQuote),
            ("type \"\\q\"", ParseErrorKind::BadEscape("\\q".into())),
            ("type \"\\x4\"", ParseErrorKind::BadEscape("\\x4\"".into())),
            (
                "type \"\\u{zz}\"",
                ParseErrorKind::BadEscape("\\u{zz}".into()),
            ),
            ("type \"\\xff\"", ParseErrorKind::BadEscape("\\xff".into())),
            (
                "type \"a\" b",
                ParseErrorKind::UnexpectedArgument("b".into()),
            ),
            ("key ctrl+zz", ParseErrorKind::UnknownKey("ctrl+zz".into())),
            ("quit now", ParseErrorKind::UnexpectedArgument("now".into())),
        ];
        for (text, kind) in cases {
            let e = err(&format!("# first\n{text}"));
            assert_eq!((e.line, &e.kind), (2, kind), "{text}");
            assert_ne!(e.to_string(), "");
        }
        assert_eq!(
            err("quit\n\n# fine\naction x").kind,
            ParseErrorKind::AfterQuit
        );
        assert_eq!(err("quit\n\n# fine\naction x").line, 4);
    }
}
