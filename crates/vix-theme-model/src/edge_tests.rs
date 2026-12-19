//! Edge cases a mutation pass (`cargo mutants`) found untested that need
//! no process-global theme state.

use super::*;

#[test]
fn region_font_attributes_combine() {
    let region = |style: Option<&str>, weight: Option<&str>| RegionColors {
        font_style: style.map(str::to_string),
        font_weight: weight.map(str::to_string),
        ..RegionColors::default()
    };
    assert_eq!(
        region(Some("italic"), Some("bold")).modifiers(),
        Modifier::ITALIC | Modifier::BOLD
    );
    assert_eq!(region(Some("italic"), None).modifiers(), Modifier::ITALIC);
    assert_eq!(region(None, Some("bold")).modifiers(), Modifier::BOLD);
    assert_eq!(
        region(Some("normal"), Some("normal")).modifiers(),
        Modifier::empty()
    );
}

#[test]
fn dark_channels_use_the_linear_part_of_the_srgb_curve() {
    // #0a0a0a against black: (10/255/12.92 + 0.05) / 0.05.
    assert!((contrast_ratio([10, 10, 10], [0, 0, 0]) - 1.060_7).abs() < 1e-4);
}

/// Font attributes, the cursor, every syntax token, the base styles and a
/// single-color theme reach the accessors. It sets the process-global theme,
/// so it runs from `tests::parsing_regions_and_names`, never on its own.
pub(super) fn global_accessors() {
    let theme = |json: &str| -> CustomTheme { serde_json::from_str(json).unwrap() };
    apply(&theme(
        r#"{ "name": "Fonts", "menu-bar": { "foreground": [1, 1, 1], "font-style": "italic" },
        "editor": { "foreground": [2, 2, 2], "background": [3, 3, 3], "cursor": [9, 9, 9] },
        "syntax": { "string": [5, 5, 5], "comment": [6, 6, 6] } }"#,
    ));
    assert!(region_modifiers(Region::MenuBar).contains(Modifier::ITALIC));
    let menu = region_base(Region::MenuBar);
    assert!(menu.add_modifier.contains(Modifier::ITALIC) && menu.fg == Some(Color::Rgb(1, 1, 1)));
    assert_eq!(editor_cursor(), Some(Color::Rgb(9, 9, 9)));
    assert_eq!(
        (syntax_color("string"), syntax_color("comment")),
        (Some(Color::Rgb(5, 5, 5)), Some(Color::Rgb(6, 6, 6)))
    );
    assert_eq!(
        base(),
        Style::default()
            .fg(Color::Rgb(2, 2, 2))
            .bg(Color::Rgb(3, 3, 3))
    );
    assert!(selected().add_modifier.contains(Modifier::REVERSED));
    let one = r#""foreground": [0, 255, 0], "background": [0, 0, 0]"#;
    apply(&theme(&format!(
        r#"{{ "name": "Mono", "menu-bar": {{ {one} }}, "status-bar": {{ {one} }},
        "left-dock": {{ {one} }}, "right-dock": {{ {one} }}, "editor": {{ {one} }} }}"#
    )));
    assert_eq!(
        crate::single_color::active(),
        Some((Color::Rgb(0, 255, 0), Color::Rgb(0, 0, 0)))
    );
}
