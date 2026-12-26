//! The order in which the parts of a line are seen. In text with letters that go from
//! right to left, that is not the order in which they are stored.

use super::lines::{Kind, Part, text_part};
use alloc::vec::Vec;
use uno::text;

/// A part of a line at its place.
pub(super) struct Placed {
    pub part: Part,
    pub x: i32,
    pub is_right_to_left: bool,
}

/// Gives the parts of a line their places, from `x` on. They stay in the order of the
/// text, but parts with text in both directions become several.
pub(super) fn place(parts: Vec<Part>, mut x: i32, is_right_to_left: bool) -> Vec<Placed> {
    let turns = |part: &Part| match &part.kind {
        Kind::Text { item, range, .. } => text::has_right_to_left(&item.text[range.clone()]),
        _ => false,
    };
    if !is_right_to_left && !parts.iter().any(turns) {
        let placed = parts.into_iter().map(|part| {
            let start = x;
            x += part.width;
            Placed {
                part,
                x: start,
                is_right_to_left,
            }
        });
        return placed.collect();
    }
    let (parts, levels) = split(parts, is_right_to_left);
    let mut order: Vec<usize> = (0..parts.len()).collect();
    text::reorder(&mut order, |&place| levels[place]);
    let mut starts = alloc::vec![0; parts.len()];
    for place in order {
        starts[place] = x;
        x += parts[place].width;
    }
    let placed = parts.into_iter().zip(starts).zip(levels);
    placed
        .map(|((part, x), level)| Placed {
            part,
            x,
            is_right_to_left: level % 2 == 1,
        })
        .collect()
}

/// Splits text where its direction changes, and finds the level of each part.
fn split(parts: Vec<Part>, is_right_to_left: bool) -> (Vec<Part>, Vec<u8>) {
    let mut characters = Vec::new();
    for part in &parts {
        match &part.kind {
            Kind::Text { item, range, .. } => characters.extend(item.text[range.clone()].chars()),
            Kind::Thing(..) => characters.push(char::REPLACEMENT_CHARACTER),
            Kind::Open(_) | Kind::Close(_) => {}
        }
    }
    let mut all = alloc::vec![0; characters.len()];
    text::levels(&characters, is_right_to_left, &mut all);
    let (mut result, mut levels): (Vec<Part>, Vec<u8>) = (Vec::new(), Vec::new());
    let mut open = Vec::new();
    let mut at = 0;
    for part in parts {
        let next = all.get(at).copied();
        match &part.kind {
            Kind::Text { item, range, .. } => {
                let whole = text_part(item, range.clone(), range.end).width;
                // This has dots behind it, or spaces that do not count.
                let more = part.width - whole;
                let mut start = range.start;
                let own = &all[at..];
                let mut characters = item.text[range.clone()].char_indices().zip(own).peekable();
                while let Some(((_, _), &level)) = characters.next() {
                    at += 1;
                    let end = match characters.peek() {
                        Some((_, next)) if **next == level => continue,
                        Some(((end, _), _)) => range.start + end,
                        None => range.end,
                    };
                    result.push(text_part(item, start..end, end));
                    levels.push(level);
                    start = end;
                }
                if let Some(last) = result.last_mut() {
                    last.width += more;
                }
                continue;
            }
            Kind::Thing(..) => {
                levels.push(next.unwrap_or(0));
                at += 1;
            }
            // The sides of an element are around all that is in it, also if some of that
            // goes the other way.
            Kind::Open(_) => {
                open.push(levels.len());
                levels.push(next.unwrap_or(u8::from(is_right_to_left)));
            }
            Kind::Close(_) => {
                let start = open.pop().unwrap_or(0);
                let least = levels[start..].iter().min().copied();
                let least = least.unwrap_or(u8::from(is_right_to_left));
                if let Some(level) = levels.get_mut(start)
                    && matches!(
                        result.get(start),
                        Some(Part {
                            kind: Kind::Open(_),
                            ..
                        })
                    )
                {
                    *level = least;
                }
                levels.push(least);
            }
        }
        result.push(part);
    }
    (result, levels)
}
