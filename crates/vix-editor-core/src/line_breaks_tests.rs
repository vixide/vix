//! Lines end at LF, CRLF and a lone CR, as the LSP specification counts
//! them (T1036): a form feed, VT, NEL, U+2028 and U+2029 are text in a line,
//! drawn as a control picture; a lone CR still ends a line, where Tree-sitter
//! and Git see text (the documented mismatch).

use crate::code::Code;
use crate::editor::Editor;
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::widgets::Widget;

/// Text to the editor, a line break to Ropey's `unicode_lines`, with the
/// glyph the text area draws for each.
const TEXT_BREAKS: [(char, char); 5] = [
    ('\u{0B}', '\u{240B}'),
    ('\u{0C}', '\u{240C}'),
    ('\u{85}', '\u{2424}'),
    ('\u{2028}', '\u{2424}'),
    ('\u{2029}', '\u{2424}'),
];

fn draw(e: &Editor, w: u16, h: u16) -> Buffer {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    e.render(area, &mut buf);
    buf
}

fn row(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width)
        .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
        .collect()
}

#[test]
fn only_lf_crlf_and_a_lone_cr_end_a_line() {
    for (ch, _) in TEXT_BREAKS {
        let code = Code::new(&format!("a{ch}b\nc\n"), "", None).unwrap();
        assert_eq!(code.len_lines(), 3, "{ch:?}");
        assert_eq!(code.line(0).to_string(), format!("a{ch}b\n"), "{ch:?}");
        assert_eq!(code.line_len(0), 3, "{ch:?}");
        assert_eq!(code.line(1).to_string(), "c\n", "{ch:?}");
        assert_eq!(code.point(4), (1, 0), "{ch:?}");
        assert_eq!(code.max_line_chars(), 3, "{ch:?}");
    }
    let code = Code::new("a\rb\r\nc\nd", "", None).unwrap();
    let lines: Vec<String> = (0..code.len_lines())
        .map(|i| code.line(i).to_string())
        .collect();
    assert_eq!(lines, ["a\r", "b\r\n", "c\n", "d"]);
}

/// The gutter numbers the lines the server and Git number, and the text
/// break is drawn as its control picture in its own cell, unwrapped,
/// soft-wrapped and with whitespace shown.
#[test]
fn the_gutter_numbers_lines_and_the_break_shows_its_picture() {
    for (ch, picture) in TEXT_BREAKS {
        for (wrap, whitespace) in [(false, false), (true, false), (false, true)] {
            let mut e = Editor::new("text", &format!("a{ch}b\nc\n"), Vec::new()).unwrap();
            e.set_soft_wrap(wrap);
            e.show_whitespace(whitespace);
            let buf = draw(&e, 20, 4);
            let (r0, r1) = (row(&buf, 0), row(&buf, 1));
            let ctx = format!("{ch:?} wrap={wrap} whitespace={whitespace}: {r0:?} {r1:?}");
            assert!(r0.trim_start().starts_with('1'), "{ctx}");
            assert!(r0.contains(&format!("a{picture}b")), "{ctx}");
            assert!(
                r1.trim_start().starts_with('2') && r1.contains('c'),
                "{ctx}"
            );
        }
    }
}

/// A click lands on the character drawn under it: the picture takes the
/// one cell the cursor math gives the character.
#[test]
fn a_click_after_a_text_break_lands_on_the_character_under_it() {
    for (ch, _) in TEXT_BREAKS {
        let mut e = Editor::new("text", &format!("a{ch}bcd\n"), Vec::new()).unwrap();
        e.show_line_numbers(false);
        e.set_left_code_padding(0);
        let area = Rect::new(0, 0, 20, 3);
        let buf = draw(&e, 20, 3);
        let x = row(&buf, 0).find('c').unwrap();
        let x = u16::try_from(row(&buf, 0)[..x].chars().count()).unwrap();
        assert_eq!(e.cursor_from_mouse(x, 0, &area), Some(3), "{ch:?}");
    }
}

/// Tree-sitter highlights the text after each break, on its line and the
/// next: highlighting goes by byte ranges, which do not depend on lines.
#[cfg(feature = "lang-rust")]
#[test]
fn tree_sitter_highlights_after_each_break() {
    use ratatui_core::style::Color;
    let comment = Color::Rgb(0, 255, 0);
    let keyword = Color::Rgb(255, 0, 0);
    for (ch, picture) in TEXT_BREAKS {
        let mut e = Editor::new("rust", &format!("// a{ch}b\nfn c() {{}}\n"), Vec::new()).unwrap();
        e.show_line_numbers(false);
        e.set_left_code_padding(0);
        e.set_syntax_theme(&[("comment", "00ff00"), ("keyword", "ff0000")]);
        let buf = draw(&e, 20, 3);
        assert_eq!(row(&buf, 0).trim_end(), format!("// a{picture}b"), "{ch:?}");
        assert_eq!(
            buf[(5, 0)].fg,
            comment,
            "{ch:?}: b, after the break, is comment"
        );
        assert_eq!(buf[(0, 1)].fg, keyword, "{ch:?}: fn on the next line");
        assert_eq!(buf[(1, 1)].fg, keyword, "{ch:?}");
    }
}

/// The mismatch, tested rather than hidden: a lone CR ends a line for Vix
/// and a language server, but Tree-sitter counts rows at `\n` only, so its
/// row for `fn` is one less than Vix's line. Highlighting still lands right
/// (it goes by bytes), and `b` is drawn on its own line in comment colour,
/// because to Tree-sitter it is still the comment's text.
#[cfg(feature = "lang-rust")]
#[test]
fn a_lone_cr_is_a_line_end_for_vix_but_not_for_tree_sitter() {
    use ratatui_core::style::Color;
    let text = "// a\rb\nfn c() {}\n";
    let mut e = Editor::new("rust", text, Vec::new()).unwrap();
    e.show_line_numbers(false);
    e.set_left_code_padding(0);
    e.set_syntax_theme(&[("comment", "00ff00"), ("keyword", "ff0000")]);
    let code = e.code_ref();
    let fn_byte = text.find("fn").unwrap();
    assert_eq!(code.char_to_line(fn_byte), 2, "Vix: `fn` is on line 2");
    let tree = code.syntax_tree().unwrap();
    let node = tree
        .root_node()
        .descendant_for_byte_range(fn_byte, fn_byte + 2)
        .unwrap();
    assert_eq!(node.start_position().row, 1, "Tree-sitter: row 1");
    let buf = draw(&e, 20, 4);
    assert_eq!(row(&buf, 1).trim_end(), "b");
    assert_eq!(buf[(0, 1)].fg, Color::Rgb(0, 255, 0), "b is comment text");
    assert_eq!(buf[(0, 2)].fg, Color::Rgb(255, 0, 0), "fn is a keyword");
}
