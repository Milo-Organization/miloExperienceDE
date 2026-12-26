//! What someone marked on the page, for scripts.

use super::Tool;
use crate::flow::boxes::TextItem;
use crate::pages::tree::{Content, Id};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("marked", 0, marked),
    ("markedText", 0, marked_text),
    ("markCount", 0, mark_count),
    ("mark", 4, mark),
    ("isMarkable", 0, is_markable),
];

/// These get lost or join when text goes onto the page.
fn is_space(c: char) -> bool {
    c.is_ascii_whitespace()
}

/// The place in what the page says for a place in what it shows, in the numbers of
/// scripts. All other letters are the same in both.
fn place_in(raw: &str, shown: &str, at: usize) -> usize {
    let before = &shown[..shown.floor_char_boundary(at)];
    let mut letters = before.chars().filter(|c| !is_space(*c)).count();
    let ends_in_space = before.ends_with(is_space);
    let mut place = 0;
    for c in raw.chars() {
        if letters == 0 && !(ends_in_space && is_space(c)) {
            break;
        }
        if !is_space(c) {
            letters -= 1;
        }
        place += c.len_utf16();
    }
    place
}

/// The other way around.
fn shown_place(raw: &str, shown: &str, place: usize) -> usize {
    let mut left = place;
    let before = raw.chars().take_while(|c| {
        let fits = left >= c.len_utf16();
        left = left.saturating_sub(c.len_utf16());
        fits
    });
    let (mut letters, mut ends_in_space) = (0, false);
    for c in before {
        ends_in_space = is_space(c);
        letters += usize::from(!ends_in_space);
    }
    let mut chars = shown.char_indices();
    let end = chars.find(|(_, c)| {
        if letters == 0 && !(ends_in_space && is_space(*c)) {
            return true;
        }
        letters = letters.saturating_sub(usize::from(!is_space(*c)));
        false
    });
    end.map_or(shown.len(), |(at, _)| at)
}

impl super::Page {
    fn raw_text_of(&self, id: Id) -> &str {
        match &self.tree().nodes[id].content {
            Content::Text(text) => text,
            _ => "",
        }
    }

    fn shown_text(&self, id: Id) -> Option<&TextItem> {
        self.view.list.text_of(id)
    }
}

/// Where the marked text starts and ends, as nodes and places in them, or null.
fn marked(engine: &mut Engine, _: Call) -> Fallible {
    let page = &engine.page;
    let Some(ends) = page.view.anchored() else {
        return Ok(Value::Null);
    };
    let ends = ends.map(|(id, at)| {
        let shown = page.shown_text(id).map_or("", |text| &text.text);
        (id, place_in(page.raw_text_of(id), shown, at))
    });
    let mut result = Vec::new();
    for (id, place) in ends {
        result.push(engine.node(Some(id)));
        result.push(Value::count(place));
    }
    Ok(engine.list(result))
}

fn marked_text(engine: &mut Engine, _: Call) -> Fallible {
    let text = engine.page.view.marked_text();
    Ok(engine.text(&text))
}

/// Changes when someone marks something else.
fn mark_count(engine: &mut Engine, _: Call) -> Fallible {
    Ok(Value::count(engine.page.view.mark_count as usize))
}

/// Is this text on the page, where someone could mark it?
fn is_markable(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.update();
    Ok(engine.page.shown_text(id).is_some().into())
}

/// mark(from, start, to, end): shows a part of the page as marked, or nothing. Both
/// nodes are text.
fn mark(engine: &mut Engine, call: Call) -> Fallible {
    let mut spots = [None; 2];
    for (number, spot) in spots.iter_mut().enumerate() {
        let node = engine.node_in(call.get(engine, 2 * number));
        let place = engine.to_number(call.get(engine, 2 * number + 1))?;
        engine.page.view.update();
        let page = &engine.page;
        *spot = node.and_then(|id| {
            let shown = &page.shown_text(id)?.text;
            let at = shown_place(page.raw_text_of(id), shown, place.max(0.0) as usize);
            page.view.spot_in((id, at))
        });
    }
    let view = &mut engine.page.view;
    view.marks = spots[0].zip(spots[1]);
    view.is_dirty = true;
    Ok(Value::Undefined)
}
