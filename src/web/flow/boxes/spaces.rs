//! Spaces and ends of lines in text.

use super::Item;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// Makes one space out of several, also across elements.
pub(super) fn clean(items: Vec<Item>) -> Vec<Item> {
    let mut result: Vec<Item> = Vec::with_capacity(items.len());
    // Spaces at the start of a line do not count.
    let mut has_space = true;
    let mut column = 0;
    let mut last_space = None;
    for item in items {
        match &item {
            Item::Text(text) => {
                let white_space = text.style.text.white_space;
                let shown = if white_space.joins {
                    join_spaces(&text.text, white_space.keeps_lines, &mut has_space)
                } else {
                    has_space = false;
                    with_tabs(&text.text, &mut column)
                };
                if shown.is_empty() {
                    continue;
                }
                last_space = (white_space.joins && has_space).then_some(result.len());
                if *shown == *text.text {
                    result.push(item);
                    continue;
                }
                result.push(Item::Text(Rc::new(text.with(&shown))));
                continue;
            }
            Item::Thing(_) => {
                has_space = false;
                last_space = None;
            }
            Item::Break(_) => {
                has_space = true;
                last_space = None;
            }
            _ => {}
        }
        result.push(item);
    }
    // Neither do spaces at the end.
    if let Some(place) = last_space
        && let Item::Text(text) = &result[place]
    {
        let shown = text.text.trim_end_matches(' ');
        let item = Item::Text(Rc::new(text.with(shown)));
        if shown.is_empty() {
            result.remove(place);
        } else {
            result[place] = item;
        }
    }
    result
}

pub(super) fn join_spaces(text: &str, keeps_lines: bool, has_space: &mut bool) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' if keeps_lines => {
                while result.ends_with(' ') {
                    result.pop();
                }
                result.push('\n');
                *has_space = true;
            }
            ' ' | '\n' | '\r' | '\t' | '\x0C' => {
                if !*has_space {
                    result.push(' ');
                }
                *has_space = true;
            }
            // Only says where a word could be cut.
            '\u{AD}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{FE0F}' | '\u{2060}' => {}
            _ => {
                result.push(c);
                *has_space = false;
            }
        }
    }
    result
}

/// Puts spaces in the places of tabs, up to the next column that goes in eights.
pub(super) fn with_tabs(text: &str, column: &mut usize) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => {
                let count = 8 - *column % 8;
                result.extend(core::iter::repeat_n(' ', count));
                *column += count;
            }
            '\r' => {}
            '\n' => {
                result.push('\n');
                *column = 0;
            }
            _ => {
                result.push(c);
                *column += 1;
            }
        }
    }
    result
}
