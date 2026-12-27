//! Lines end where language servers end them (T1036): a form feed, VT,
//! NEL, U+2028 and U+2029 are text, so a server's line N is the buffer's
//! line N; LF, CRLF and a lone CR end a line for both.

use crate::app::cov4::{app_at, temp};
use crate::app::{App, char_to_lsp_pos, lsp_pos_to_char};
use crate::lsp_core::Encoding;

/// The characters that end a line for Ropey's `unicode_lines` but not for
/// a language server, Git or Tree-sitter.
const TEXT_BREAKS: [char; 5] = ['\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'];

fn with_text(tag: &str, text: &str) -> App {
    let mut a = app_at(&temp(tag));
    a.editor.new_tab_with_content(text);
    a.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
    a
}

/// A diagnostic a server puts on line 1 of `a<FF>b\nc\n` underlines `c`,
/// not `b`; and so for every character that is text to the server.
#[test]
fn a_diagnostic_after_a_form_feed_lands_on_its_line() {
    for ch in TEXT_BREAKS {
        let text = format!("a{ch}b\nc\n");
        let a = with_text("t1036-diag", &text);
        let code = a.editor.active_tab().unwrap().editor.code_ref();
        let enc = Encoding::default();
        assert_eq!(code.len_lines(), 3, "{ch:?}: two lines and the empty last");
        let start = lsp_pos_to_char(code, 1, 0, enc);
        let end = lsp_pos_to_char(code, 1, 1, enc);
        assert_eq!(code.slice(start, end), "c", "{ch:?}");
        // The character itself is a column of line 0, in the server's units.
        assert_eq!(lsp_pos_to_char(code, 0, 2, enc), 2, "{ch:?}");
    }
}

/// Buffer offsets go to the server's (line, character) and back unchanged,
/// in each encoding, around every text break, CRLF and a lone CR.
#[test]
fn lsp_positions_round_trip_around_each_break() {
    let mut texts: Vec<String> = TEXT_BREAKS
        .iter()
        .map(|ch| format!("x{ch}y\nz\n"))
        .collect();
    texts.push("x\r\ny\rz\n".to_string());
    for text in &texts {
        let a = with_text("t1036-round", text);
        let code = a.editor.active_tab().unwrap().editor.code_ref();
        for enc in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            // Between a CR and its LF is not a position (T1123).
            let inside_crlf = |at: usize| {
                text.chars()
                    .take(at + 1)
                    .skip(at.saturating_sub(1))
                    .eq("\r\n".chars())
            };
            for offset in (0..=code.len()).filter(|&at| !inside_crlf(at)) {
                let (line, character) = char_to_lsp_pos(code, offset, enc);
                assert_eq!(
                    lsp_pos_to_char(code, line, character, enc),
                    offset,
                    "{text:?} {enc:?} at {offset}"
                );
            }
        }
        // `z` is on the server's line 1 (FF and friends) or 2 (CRLF then CR).
        let z = text.chars().position(|c| c == 'z').unwrap();
        let want = if text.contains('\r') { 2 } else { 1 };
        assert_eq!(
            char_to_lsp_pos(code, z, Encoding::Utf16),
            (want, 0),
            "{text:?}"
        );
    }
}

/// A lone CR ends a line for the server as it does for Vix (the LSP
/// specification counts `\r` as a line end).
#[test]
fn a_lone_cr_ends_a_line_for_vix_and_the_server() {
    let a = with_text("t1036-cr", "a\rb\nc\n");
    let code = a.editor.active_tab().unwrap().editor.code_ref();
    let enc = Encoding::default();
    assert_eq!(code.len_lines(), 4);
    assert_eq!(lsp_pos_to_char(code, 1, 0, enc), 2, "line 1 is b");
    assert_eq!(lsp_pos_to_char(code, 2, 0, enc), 4, "line 2 is c");
}

/// A jump to a server's position (go to definition, a reference row) lands
/// on the server's line past a form feed.
#[test]
fn a_jump_to_a_server_position_lands_past_a_form_feed() {
    for ch in TEXT_BREAKS {
        let mut a = with_text("t1036-jump", &format!("a{ch}b\nccc\n"));
        a.goto_lsp_position(1, 2, Encoding::Utf16);
        let ed = &a.editor.active_tab().unwrap().editor;
        assert_eq!(ed.get_cursor(), 6, "{ch:?}: the last c");
    }
}

/// A snippet's tabstop lands where it does in an LF buffer (T1123).
#[test]
fn a_snippet_in_a_crlf_buffer_keeps_its_tabstop() {
    let mut a = with_text("t1123-snippet", "\r\n");
    a.insert_snippet_body("a {\nb\nc $1\n}");
    let ed = &a.editor.active_tab().unwrap().editor;
    assert_eq!(ed.get_content(), "a {\r\nb\r\nc \r\n}\r\n");
    assert_eq!(ed.code_ref().point(ed.get_cursor()), (2, 2));
}

/// The same through an accepted snippet completion (T1123).
#[test]
fn a_completion_snippet_in_a_crlf_buffer_keeps_its_tabstop() {
    let mut a = with_text("t1123-completion", "\r\n");
    let mut item = crate::lsp_core::CompletionItem::new("a", "a {\nb\nc $1\n}");
    item.insert_text_format = Some(2);
    a.completion = Some(crate::app::completion::CompletionPopup::new(
        vec![item],
        false,
        0,
        "",
    ));
    a.accept_completion();
    let ed = &a.editor.active_tab().unwrap().editor;
    assert_eq!(ed.get_content(), "a {\r\nb\r\nc \r\n}\r\n");
    assert_eq!(ed.code_ref().point(ed.get_cursor()), (2, 2));
}
