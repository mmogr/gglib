//! The colours of [`get_markdown_skin`], read from the skin's fields: what is
//! printed also depends on `NO_COLOR`.

use crossterm::style::{Attribute, Color};
use termimad::{CompoundStyle, MadSkin};

use super::get_markdown_skin;

/// Whether `color` is one of the six normal colours of the terminal's palette.
/// Black, white, the bright colours and every fixed colour are left out: each
/// of them is hard to read on one background or the other.
fn is_normal_palette_colour(color: Color) -> bool {
    matches!(
        color,
        Color::DarkRed
            | Color::DarkGreen
            | Color::DarkYellow
            | Color::DarkBlue
            | Color::DarkMagenta
            | Color::DarkCyan
    )
}

/// The styles of headings, code and bullets, each with its name for a failure message.
fn coloured_styles(skin: &MadSkin) -> Vec<(String, &CompoundStyle)> {
    let mut styles = vec![
        ("inline code".to_owned(), &skin.inline_code),
        ("code block".to_owned(), &skin.code_block.compound_style),
        ("bullet".to_owned(), skin.bullet.compound_style()),
    ];
    for (i, header) in skin.headers.iter().enumerate() {
        styles.push((format!("heading {}", i + 1), &header.compound_style));
    }
    styles
}

#[test]
fn body_text_keeps_the_terminals_own_colours() {
    let skin = get_markdown_skin();
    for (name, style) in [
        ("paragraph", &skin.paragraph.compound_style),
        ("bold", &skin.bold),
        ("italic", &skin.italic),
        ("strikeout", &skin.strikeout),
    ] {
        assert_eq!(style.object_style.foreground_color, None, "{name}");
        assert_eq!(style.object_style.background_color, None, "{name}");
    }
}

#[test]
fn bold_and_italic_are_still_drawn_as_such() {
    let skin = get_markdown_skin();
    assert!(skin.bold.object_style.attributes.has(Attribute::Bold));
    assert!(skin.italic.object_style.attributes.has(Attribute::Italic));
}

#[test]
fn headings_code_and_bullets_have_a_normal_palette_colour_and_no_background() {
    let skin = get_markdown_skin();
    for (name, style) in coloured_styles(&skin) {
        let foreground = style.object_style.foreground_color;
        assert!(
            foreground.is_some_and(is_normal_palette_colour),
            "{name}: {foreground:?}"
        );
        assert_eq!(style.object_style.background_color, None, "{name}");
    }
}
