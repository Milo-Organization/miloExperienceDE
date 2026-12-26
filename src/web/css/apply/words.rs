//! What single words stand for.

use crate::css::style::{Align, Display, LineStyle};
use crate::css::token::Token;

/// The word in small letters, if there is only one.
pub(super) fn word(tokens: &[Token]) -> Option<alloc::string::String> {
    match tokens {
        [Token::Word(word), ..] => Some(word.to_ascii_lowercase()),
        _ => None,
    }
}

/// Four values for all sides, where the last ones can be left out.
pub fn four<T: Clone>(values: &[T]) -> Option<[T; 4]> {
    let get = |place: usize| values.get(place).cloned();
    Some(match values.len() {
        1 => [get(0)?, get(0)?, get(0)?, get(0)?],
        2 => [get(0)?, get(1)?, get(0)?, get(1)?],
        3 => [get(0)?, get(1)?, get(2)?, get(1)?],
        4 => [get(0)?, get(1)?, get(2)?, get(3)?],
        _ => return None,
    })
}

pub(super) fn align(word: &str) -> Option<Align> {
    Some(match word {
        "normal" | "auto" => Align::Normal,
        "start" | "flex-start" | "left" | "self-start" => Align::Start,
        "end" | "flex-end" | "right" | "self-end" => Align::End,
        "center" | "anchor-center" => Align::Center,
        "stretch" => Align::Stretch,
        "baseline" | "first" => Align::Baseline,
        "space-between" => Align::SpaceBetween,
        "space-around" => Align::SpaceAround,
        "space-evenly" => Align::SpaceEvenly,
        _ => return None,
    })
}

/// Reads where something goes, in one direction. "safe" and the like do not matter.
pub(super) fn alignment(tokens: &[Token]) -> Option<Align> {
    let mut found = tokens.iter().filter_map(|token| match token {
        Token::Word(word) => align(&word.to_ascii_lowercase()),
        _ => None,
    });
    found.next()
}

/// The same for both directions, first across and then along.
pub(super) fn alignments(tokens: &[Token]) -> Option<(Align, Align)> {
    let first = alignment(tokens)?;
    let second = tokens.get(1..).and_then(alignment);
    Some((first, second.unwrap_or(first)))
}

pub(super) fn line_style(word: &str) -> Option<LineStyle> {
    Some(match word {
        "none" | "hidden" => LineStyle::None,
        "solid" | "inset" | "outset" | "ridge" | "groove" => LineStyle::Solid,
        "dashed" => LineStyle::Dashed,
        "dotted" => LineStyle::Dotted,
        "double" => LineStyle::Double,
        _ => return None,
    })
}

pub(super) fn display(word: &str, tokens: &[Token]) -> Option<Display> {
    // There can be two words, as in "inline flex".
    if let [Token::Word(_), Token::Word(second)] = tokens {
        return Some(match (word, &**second) {
            ("inline", "flex") => Display::InlineFlex,
            ("inline", "grid") => Display::InlineGrid,
            ("inline", _) => Display::InlineBlock,
            ("block", "flow-root") => Display::FlowRoot,
            (_, second) => display(second, &[])?,
        });
    }
    Some(match word {
        "none" => Display::None,
        "contents" => Display::Contents,
        "inline" | "ruby" => Display::Inline,
        "inline-block" => Display::InlineBlock,
        "block" | "flow" => Display::Block,
        "flow-root" => Display::FlowRoot,
        "list-item" => Display::ListItem,
        "flex" | "-webkit-flex" | "-webkit-box" | "-ms-flexbox" => Display::Flex,
        "inline-flex" | "-webkit-inline-flex" | "-webkit-inline-box" => Display::InlineFlex,
        "grid" => Display::Grid,
        "inline-grid" => Display::InlineGrid,
        "table" => Display::Table,
        "inline-table" => Display::InlineTable,
        "table-row-group" | "table-header-group" | "table-footer-group" => Display::Rows,
        "table-row" => Display::Row,
        "table-cell" => Display::Cell,
        "table-caption" => Display::Caption,
        "table-column" | "table-column-group" => Display::Columns,
        _ => return None,
    })
}
