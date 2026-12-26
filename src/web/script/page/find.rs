//! Finds elements on the page.

use super::Tool;
use crate::css::select::{self, Selector, States};
use crate::pages::tree::{Id, TOP, atom};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::rc::Rc;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("querySelector", 1, find_first),
    ("querySelectorAll", 1, find_all),
    ("matches", 1, matches),
    ("closest", 1, closest),
    ("getElementById", 1, by_id),
    ("whole", 1, whole),
];

impl Engine {
    fn selectors(&mut self, value: Value) -> Fallible<Rc<Vec<Selector>>> {
        let text = self.to_string(value)?;
        let name = self.names.add_str(&text);
        if let Some(known) = self.page.selectors.get(&name) {
            return Ok(known.clone());
        }
        let Some(list) = select::read(&text, None).filter(|list| !list.is_empty()) else {
            let text = alloc::format!("'{text}' is not a valid selector.");
            return self.page_error("SyntaxError", &text);
        };
        let list = Rc::new(list);
        self.page.selectors.insert(name, list.clone());
        Ok(list)
    }

    /// All elements in a node that fit, or only the first one.
    fn find_in(&mut self, id: Id, list: &[Selector], is_one: bool) -> Vec<Id> {
        let mut found = Vec::new();
        self.page.with_states(id, |tree, states: &States| {
            for node in tree.inside(id) {
                if tree.element(node).is_some()
                    && list.iter().any(|one| one.is_on(tree, node, states))
                {
                    found.push(node);
                    if is_one {
                        break;
                    }
                }
            }
        });
        found
    }
}

fn find_first(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let list = engine.selectors(call.get(engine, 0))?;
    let found = engine.find_in(id, &list, true).pop();
    Ok(engine.node(found))
}

fn find_all(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let list = engine.selectors(call.get(engine, 0))?;
    let found = engine.find_in(id, &list, false);
    Ok(engine.node_list(found))
}

fn matches(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let list = engine.selectors(call.get(engine, 0))?;
    let fits = engine.page.with_states(id, |tree, states| {
        list.iter().any(|one| one.is_on(tree, id, states))
    });
    Ok(fits.into())
}

fn closest(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let list = engine.selectors(call.get(engine, 0))?;
    let found = engine.page.with_states(id, |tree, states| {
        let mut around = tree.around(id);
        around.find(|&id| {
            tree.element(id).is_some() && list.iter().any(|one| one.is_on(tree, id, states))
        })
    });
    Ok(engine.node(found))
}

fn by_id(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let found = engine.page.by_id(id, &name);
    Ok(engine.node(found))
}

/// The first element of the page with a name, such as "body".
fn whole(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    let name = atom(&name);
    let tree = engine.page.tree();
    let html = tree.children(TOP).find(|&id| tree.element(id).is_some());
    let found = if name == atom("html") {
        html
    } else {
        html.and_then(|html| {
            let mut children = tree.children(html);
            children.find(|&id| tree.element(id).is_some_and(|element| element.name == name))
        })
    };
    Ok(engine.node(found))
}
