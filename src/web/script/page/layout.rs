//! Where things are on the page, and how far it is scrolled.

use super::Tool;
use crate::css::media::Condition;
use crate::css::style::{Display, Position};
use crate::pages::tree::{Id, Tree, atom};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::collections::BTreeSet;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("area", 0, area),
    ("edges", 0, edges),
    ("offsetParent", 0, offset_parent),
    ("window", 0, window),
    ("scrollTo", 2, scroll_to),
    ("at", 2, at),
    ("allAt", 2, all_at),
    ("fitsMedia", 1, fits_media),
    ("picture", 0, picture),
    ("focus", 1, focus),
    ("focused", 0, focused),
];

fn numbers<const COUNT: usize>(engine: &mut Engine, numbers: [i32; COUNT]) -> Value {
    engine.list(numbers.into_iter().map(Value::Int).collect())
}

/// Where an element is in the window: left, top, width and height. Null if it is
/// nowhere.
fn area(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.update();
    let view = &engine.page.view;
    let Some((area, hold)) = view.area_of_node(id) else {
        return Ok(Value::Null);
    };
    let y = area.y + hold.shift(view.scroll) - view.scroll;
    Ok(numbers(engine, [area.x, y, area.width, area.height]))
}

/// How wide the borders of an element are, all four from the top on.
fn edges(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.update();
    let style = engine.page.view.styles.get(id);
    let sizes = style.map_or([0; 4], |style| {
        core::array::from_fn(|side| style.border[side].size())
    });
    Ok(numbers(engine, sizes))
}

/// The element that the place of another one is counted from.
fn offset_parent(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.update();
    let view = &engine.page.view;
    let tree = engine.page.tree();
    let style = view.styles.get(id);
    let is_nowhere = style
        .is_none_or(|style| style.display == Display::None || style.position == Position::Fixed);
    if is_nowhere || tree.is(id, "body") {
        return Ok(Value::Null);
    }
    let found = tree.around(id).skip(1).find(|&around| {
        let style = view.styles.get(around);
        style.is_some_and(|style| style.position != Position::Static)
            || ["body", "td", "th", "table"]
                .iter()
                .any(|name| tree.is(around, name))
    });
    Ok(engine.node(found))
}

/// The size of the window and of the page, how far it is scrolled, and whether it
/// should be dark.
fn window(engine: &mut Engine, call: Call) -> Fallible {
    // Only the size of the page depends on what changed.
    if engine.is_true(call.get(engine, 0)) {
        engine.page.view.update();
    }
    let view = &engine.page.view;
    let window = view.window();
    let height = view.list.height.max(window.height);
    let width = view.list.width.max(window.width);
    let numbers_now = [
        window.width,
        window.height,
        width,
        height,
        view.scroll,
        i32::from(window.is_dark),
    ];
    Ok(numbers(engine, numbers_now))
}

/// scrollTo(y, isSmooth)
fn scroll_to(engine: &mut Engine, call: Call) -> Fallible {
    let y = engine.to_number(call.get(engine, 0))?;
    let is_smooth = engine.is_true(call.get(engine, 1));
    let view = &mut engine.page.view;
    view.update();
    let last = view.last(view.window().height);
    view.goal = (y as i32).clamp(0, last);
    if !is_smooth {
        view.scroll = view.goal;
    }
    Ok(Value::Undefined)
}

fn place(engine: &mut Engine, call: Call) -> Fallible<(i32, i32)> {
    let x = engine.to_number(call.get(engine, 0))?;
    let y = engine.to_number(call.get(engine, 1))?;
    engine.page.view.update();
    Ok((x as i32, y as i32))
}

/// The element on top at a place in the window.
fn at(engine: &mut Engine, call: Call) -> Fallible {
    let (x, y) = place(engine, call)?;
    let view = &engine.page.view;
    let found = view.list.node_at(x, y, view.scroll);
    let window = view.window();
    let is_in = (0..window.width).contains(&x) && (0..window.height).contains(&y);
    let html = engine.page.tree().find("html").filter(|_| is_in);
    Ok(engine.node(found.or(html)))
}

fn all_at(engine: &mut Engine, call: Call) -> Fallible {
    let (x, y) = place(engine, call)?;
    let view = &engine.page.view;
    let tree = engine.page.tree();
    let around = view.list.node_at(x, y, view.scroll).into_iter();
    let around = around.flat_map(|id| tree.around(id));
    let found: Vec<Id> = around.filter(|&id| tree.element(id).is_some()).collect();
    let found = found.into_iter().map(|id| engine.node(Some(id))).collect();
    Ok(engine.list(found))
}

fn fits_media(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let window = engine.page.view.window();
    Ok(Condition::media(&text).fits(&window).into())
}

/// The size of the picture that an element shows, and 0 while it loads, 1 when it is
/// there or 2 if it will never be.
fn picture(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let (width, height, state) = engine.page.picture_state(id);
    Ok(numbers(engine, [width, height, state]))
}

impl super::Page {
    /// The size of the picture of an element, and how far loading it is.
    pub fn picture_state(&self, id: Id) -> (i32, i32, i32) {
        let document = self.document();
        let Some(address) = document.image_of(id) else {
            return (0, 0, 1);
        };
        match self.view.pictures.size(&address) {
            Some((width, height)) => (width, height, 1),
            None if self.view.pictures.has_failed(&address) => (0, 0, 2),
            None => (0, 0, 0),
        }
    }

    /// The first element with a name for one element, in a node.
    pub fn by_id(&mut self, root: Id, name: &str) -> Option<Id> {
        let wanted = atom(name.trim());
        if name.is_empty() {
            return None;
        }
        let is_it = |tree: &Tree, id: Id| tree.element(id).is_some_and(|e| e.id == wanted);
        if let Some(&known) = self.ids.get(&wanted) {
            let tree = self.tree();
            if is_it(tree, known) && tree.top_of(known) == root {
                return Some(known);
            }
        }
        // Many scripts look for something again and again that is not there.
        let version = self.tree().version;
        if self.missed.0 != version {
            self.missed = (version, BTreeSet::new());
        } else if self.missed.1.contains(&(root, wanted)) {
            return None;
        }
        let tree = self.tree();
        let found = tree.inside(root).find(|&id| is_it(tree, id));
        match found {
            Some(found) => self.ids.insert(wanted, found).map_or((), drop),
            None => drop(self.missed.1.insert((root, wanted))),
        }
        found
    }
}

/// focus(node): what gets the keys from now on. Null for nothing.
fn focus(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_in(call.get(engine, 0));
    engine.page.view.focus_node(id);
    Ok(Value::Undefined)
}

fn focused(engine: &mut Engine, _: Call) -> Fallible {
    let focused = engine.page.view.focus;
    Ok(engine.node(focused))
}
