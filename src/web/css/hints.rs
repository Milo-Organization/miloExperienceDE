//! Attributes that change how something looks, from before there were styles.

use super::names::Property;
use super::sheet::Line;
use super::token::{Token, Unit};
use crate::pages::tree::{Atom, Id, Tree, atom};
use alloc::vec::Vec;

const SIZED: [Atom; 10] = [
    atom("img"),
    atom("table"),
    atom("td"),
    atom("th"),
    atom("video"),
    atom("iframe"),
    atom("canvas"),
    atom("object"),
    atom("svg"),
    atom("hr"),
];

/// Reads "120", "50%" and "100px".
fn length(text: &str) -> Option<Token> {
    let (number, rest) = super::token::number(text.trim_ascii())?;
    let unit = match rest.trim_ascii() {
        "%" => return Some(Token::Percent(number)),
        "em" => Unit::Em,
        "rem" => Unit::Rem,
        _ => Unit::Px,
    };
    Some(Token::Size(number, unit))
}

fn color(text: &str) -> Option<Token> {
    let text = text.trim_ascii();
    let hash = text.strip_prefix('#').unwrap_or(text);
    let is_hash = matches!(hash.len(), 3 | 6) && hash.bytes().all(|b| b.is_ascii_hexdigit());
    Some(if is_hash {
        Token::Hash(hash.into())
    } else {
        super::token::tokens(text).pop()?
    })
}

pub fn lines(tree: &Tree, id: Id) -> Vec<Line> {
    let mut result = Vec::new();
    let Some(element) = tree.element(id) else {
        return result;
    };
    let word = |text: &str| Some(Token::Word(text.into()));
    if element.attributes.is_empty() && !element.is("td") && !element.is("th") {
        return result;
    }
    if element.is_drawing {
        // Drawings say how they look in the same words, but as attributes.
        const LOOKS: [(&str, Property); 7] = [
            ("fill", Property::Fill),
            ("stroke", Property::Stroke),
            ("stroke-width", Property::StrokeWidth),
            ("opacity", Property::Opacity),
            ("display", Property::Display),
            ("visibility", Property::Visibility),
            ("color", Property::Color),
        ];
        for (name, property) in LOOKS {
            let tokens = element.get(name).map(super::token::tokens);
            if let Some(tokens) = tokens.filter(|tokens| !tokens.is_empty()) {
                result.push(Line {
                    property,
                    value: tokens.into(),
                    is_important: false,
                    has_names: false,
                });
            }
        }
        if !element.is("svg") {
            return result;
        }
    }
    let mut add = |property: Property, value: Option<Token>| {
        if let Some(value) = value {
            result.push(Line {
                property,
                value: [value].into(),
                is_important: false,
                has_names: false,
            });
        }
    };
    if SIZED.contains(&element.name) {
        let size = |name: &str| element.get(name).and_then(length);
        let (width, height) = (size("width"), size("height"));
        if (element.is("img") || element.is("video"))
            && let (Some(Token::Size(width, _)), Some(Token::Size(height, _))) = (&width, &height)
            && *height > 0.0
        {
            // The shape is known before the picture is there.
            add(Property::AspectRatio, Some(Token::Number(width / height)));
        }
        add(Property::Width, width);
        add(Property::Height, height);
    }
    if element.is("td") || element.is("th") {
        let table = tree.around(id).find(|&node| tree.is(node, "table"));
        let table = table.and_then(|table| tree.element(table));
        if let Some(table) = table {
            add(Property::Padding, table.get("cellpadding").and_then(length));
            if table.get("border").is_some_and(|border| border != "0") {
                add(Property::BorderWidth, Some(Token::Size(1.0, Unit::Px)));
                add(Property::BorderStyle, word("solid"));
                add(Property::BorderColor, Some(Token::Hash("999".into())));
            }
        }
        if element.has("nowrap") {
            add(Property::WhiteSpace, word("nowrap"));
        }
    }
    if element.is("table") {
        add(
            Property::BorderSpacing,
            element.get("cellspacing").and_then(length),
        );
        if let Some(border) = element.get("border").and_then(length)
            && border != Token::Size(0.0, Unit::Px)
        {
            add(Property::BorderWidth, Some(border));
            add(Property::BorderStyle, word("solid"));
            add(Property::BorderColor, Some(Token::Hash("999".into())));
        }
    }
    for attribute in &element.attributes {
        const COLOR: Atom = atom("color");
        const BACK: Atom = atom("bgcolor");
        const ALIGN: Atom = atom("align");
        const UPRIGHT: Atom = atom("valign");
        const TEXT: Atom = atom("text");
        const SIZE: Atom = atom("size");
        const DIRECTION: Atom = atom("dir");
        let value = &*attribute.value;
        match attribute.name {
            BACK => add(Property::BackgroundColor, color(value)),
            COLOR if element.is("font") => add(Property::Color, color(value)),
            TEXT if element.is("body") => add(Property::Color, color(value)),
            SIZE if element.is("font") => {
                let sizes = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];
                let number = super::token::number(value).map_or(3.0, |(number, _)| number);
                let is_step = value.starts_with(['+', '-']);
                let place = if is_step { number + 3.0 } else { number };
                let size = sizes[(place.clamp(1.0, 7.0) as usize) - 1];
                add(Property::FontSize, Some(Token::Size(size, Unit::Px)));
            }
            DIRECTION => {
                let is_right_to_left = match value.to_ascii_lowercase().as_str() {
                    "rtl" => true,
                    "ltr" => false,
                    "auto" => uno::text::starts_right_to_left(tree.text(id).chars()),
                    _ => continue,
                };
                let value = if is_right_to_left { "rtl" } else { "ltr" };
                add(Property::Direction, word(value));
            }
            UPRIGHT => add(Property::VerticalAlign, word(value)),
            ALIGN => {
                let value = value.to_ascii_lowercase();
                let is_box = element.is("table");
                let floats = is_box || element.is("img");
                match value.as_str() {
                    "left" | "right" if floats => add(Property::Float, word(&value)),
                    "center" if is_box => {
                        add(Property::MarginLeft, word("auto"));
                        add(Property::MarginRight, word("auto"));
                    }
                    "middle" if element.is("img") => add(Property::VerticalAlign, word("middle")),
                    "center" | "middle" if element.is("div") || element.is("p") => {
                        add(Property::TextAlign, word("-webkit-center"));
                    }
                    _ => add(Property::TextAlign, word(&value)),
                }
            }
            _ => {}
        }
    }
    result
}
