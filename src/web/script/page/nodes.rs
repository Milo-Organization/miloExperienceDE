//! Reads the tree of the page: what is around a node, and what it says.

use super::Tool;
use crate::pages::tree::{Content, Element, Id, TOP, Tree, atom};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::string::String;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("prototype", 2, prototype),
    ("document", 0, document),
    ("nodeType", 0, node_type),
    ("nodeName", 0, node_name),
    ("localName", 0, local_name),
    ("isDrawing", 0, is_drawing),
    ("parentNode", 0, parent),
    ("parentElement", 0, parent_element),
    ("firstChild", 0, first_child),
    ("lastChild", 0, last_child),
    ("previousSibling", 0, previous_sibling),
    ("nextSibling", 0, next_sibling),
    ("firstElementChild", 0, first_element),
    ("lastElementChild", 0, last_element),
    ("previousElementSibling", 0, previous_element),
    ("nextElementSibling", 0, next_element),
    ("childElementCount", 0, element_count),
    ("isConnected", 0, is_connected),
    ("contains", 1, contains),
    ("compareDocumentPosition", 1, compare),
    ("getRootNode", 1, root),
    ("around", 0, around),
    ("textContent", 0, text_content),
    ("data", 0, data),
    ("getAttribute", 1, get_attribute),
    ("hasAttribute", 1, has_attribute),
    ("hasAttributes", 0, has_attributes),
    ("attributeNames", 0, attribute_names),
    ("content", 0, content),
    ("shadow", 0, shadow),
    ("host", 0, host),
    ("declared", 0, declared),
];

type Way = fn(&Tree, Id) -> Option<Id>;

fn go(engine: &mut Engine, call: Call, way: Way) -> Fallible {
    let id = engine.node_of(call.this)?;
    let found = way(engine.page.tree(), id);
    Ok(engine.node(found))
}

/// prototype(name, object): what the objects of a tag are made from.
fn prototype(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    if let Value::Object(id) = call.get(engine, 1) {
        engine.page.prototypes.insert(atom(&name), id);
    }
    Ok(Value::Undefined)
}

fn document(engine: &mut Engine, _: Call) -> Fallible {
    Ok(engine.node(Some(TOP)))
}

fn node_type(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    Ok(Value::Int(match engine.page.tree().nodes[id].content {
        Content::Element(_) => 1,
        Content::Text(_) => 3,
        Content::Comment(_) => 8,
        Content::Document => 9,
        Content::Fragment => 11,
    }))
}

fn node_name(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let tree = engine.page.tree();
    let name: String = match &tree.nodes[id].content {
        Content::Element(element) if element.is_drawing => tree.name_of(element).into(),
        Content::Element(element) => tree.name_text(element.name).to_ascii_uppercase(),
        Content::Text(_) => "#text".into(),
        Content::Comment(_) => "#comment".into(),
        Content::Document => "#document".into(),
        Content::Fragment => "#document-fragment".into(),
    };
    let name = engine.names.add_str(&name);
    Ok(engine.name_text(name))
}

fn local_name(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let tree = engine.page.tree();
    let element = tree.element(id);
    let text = element.map_or("", |element| tree.name_of(element));
    let name: String = if element.is_some_and(|element| element.is_drawing) {
        // Without what comes before a colon.
        text.rsplit(':').next().unwrap_or(text).into()
    } else {
        text.to_ascii_lowercase()
    };
    let name = engine.names.add_str(&name);
    Ok(engine.name_text(name))
}

fn is_drawing(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let element = engine.page.tree().element(id);
    Ok(element.is_some_and(|element| element.is_drawing).into())
}

fn parent(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| tree.nodes[id].parent)
}

fn parent_element(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| {
        tree.nodes[id]
            .parent
            .filter(|&id| tree.element(id).is_some())
    })
}

fn first_child(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| tree.nodes[id].first)
}

fn last_child(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| tree.nodes[id].last)
}

fn previous_sibling(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| tree.nodes[id].before)
}

fn next_sibling(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| tree.nodes[id].next)
}

fn first_element(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| {
        tree.children(id).find(|&id| tree.element(id).is_some())
    })
}

fn last_element(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| {
        let last = tree.nodes[id].last?;
        match tree.element(last) {
            Some(_) => Some(last),
            None => tree.element_before(last),
        }
    })
}

fn previous_element(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, Tree::element_before)
}

fn next_element(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, Tree::element_after)
}

fn element_count(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let tree = engine.page.tree();
    let children = tree.children(id).filter(|&id| tree.element(id).is_some());
    Ok(Value::count(children.count()))
}

fn is_connected(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    Ok(engine.page.tree().is_shown(id).into())
}

fn contains(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let other = engine.node_in(call.get(engine, 0));
    let tree = engine.page.tree();
    Ok(other
        .is_some_and(|other| tree.around(other).any(|node| node == id))
        .into())
}

/// Says where another node is, with one bit for each thing that is true.
fn compare(engine: &mut Engine, call: Call) -> Fallible {
    let one = engine.node_of(call.this)?;
    let two = engine.node_of(call.get(engine, 0))?;
    if one == two {
        return Ok(Value::Int(0));
    }
    let tree = engine.page.tree();
    let path = |id: Id| {
        let mut path: Vec<Id> = tree.around(id).collect();
        path.reverse();
        path
    };
    let (first, second) = (path(one), path(two));
    let same = first
        .iter()
        .zip(&second)
        .take_while(|(a, b)| a == b)
        .count();
    Ok(Value::Int(if same == 0 {
        1 | 32 | if one < two { 4 } else { 2 }
    } else if same == first.len() {
        16 | 4
    } else if same == second.len() {
        8 | 2
    } else {
        let is_after = tree.children(first[same - 1]).find_map(|id| match id {
            id if id == first[same] => Some(true),
            id if id == second[same] => Some(false),
            _ => None,
        });
        if is_after == Some(true) { 4 } else { 2 }
    }))
}

fn root(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let options = call.get(engine, 0);
    let is_whole = match options {
        Value::Object(_) => {
            let value = engine.get_str(options, "composed")?;
            engine.is_true(value)
        }
        _ => false,
    };
    let tree = engine.page.tree();
    let mut top = tree.top_of(id);
    while is_whole && let Some(host) = tree.nodes[top].host {
        top = tree.top_of(host);
    }
    Ok(engine.node(Some(top)))
}

/// Everything around a node from the inside, itself first. Goes on around the
/// element that shows a fragment.
fn around(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let nodes: Vec<Id> = engine.page.tree().around_shown(id).collect();
    let nodes = nodes.into_iter().map(|id| engine.node(Some(id))).collect();
    Ok(engine.list(nodes))
}

fn text_content(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let tree = engine.page.tree();
    let text = match &tree.nodes[id].content {
        Content::Text(text) | Content::Comment(text) => text.clone(),
        Content::Document => return Ok(Value::Null),
        _ => {
            let mut all = String::new();
            for id in tree.inside(id) {
                if let Content::Text(text) = &tree.nodes[id].content {
                    all.push_str(text);
                }
            }
            all
        }
    };
    Ok(engine.text(&text))
}

fn data(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    match &engine.page.tree().nodes[id].content {
        Content::Text(text) | Content::Comment(text) => {
            let text = text.clone();
            Ok(engine.text(&text))
        }
        _ => Ok(Value::Undefined),
    }
}

/// Asks an element for an attribute by a name that a script gives.
fn attribute<T>(
    engine: &mut Engine,
    call: Call,
    read: impl FnOnce(&Element, u64) -> T,
) -> Fallible<Option<T>> {
    let id = engine.node_of(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let name = crate::pages::tree::small_atom(&name);
    let element = engine.page.tree().element(id);
    Ok(element.map(|element| read(element, name)))
}

fn get_attribute(engine: &mut Engine, call: Call) -> Fallible {
    let value = attribute(engine, call, |element, name| {
        element.get_atom(name).map(String::from)
    })?;
    Ok(match value.flatten() {
        Some(value) => engine.text(&value),
        None => Value::Null,
    })
}

fn has_attribute(engine: &mut Engine, call: Call) -> Fallible {
    let is_there = attribute(engine, call, |element, name| {
        element.get_atom(name).is_some()
    })?;
    Ok(is_there.unwrap_or(false).into())
}

fn has_attributes(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let element = engine.page.tree().element(id);
    Ok(element.is_some_and(|e| !e.attributes.is_empty()).into())
}

fn attribute_names(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let tree = engine.page.tree();
    let names: Vec<String> = tree.element(id).map_or(Vec::new(), |element| {
        let names = element.attributes.iter();
        names.map(|one| tree.name_text(one.name).into()).collect()
    });
    let names = names.iter().map(|name| engine.text(name)).collect();
    Ok(engine.list(names))
}

/// The fragment of a template.
fn content(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let own = engine.page.tree_mut().content_of(id);
    Ok(engine.node(Some(own)))
}

/// What an element shows in place of its children. Makes that if a script says so.
fn shadow(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let wants_new = engine.is_true(call.get(engine, 0));
    let tree = engine.page.tree_mut();
    if tree.is(id, "template") {
        return Ok(Value::Null);
    }
    if tree.nodes[id].own.is_none() && wants_new {
        let own = tree.add(Content::Fragment);
        tree.nodes[id].own = Some(own);
        tree.nodes[own].host = Some(id);
        tree.version += 1;
    }
    let own = tree.nodes[id].own;
    Ok(engine.node(own))
}

/// All elements that show something else because the HTML said so.
fn declared(engine: &mut Engine, _: Call) -> Fallible {
    let nodes = engine.page.tree().nodes.iter();
    let hosts: Vec<Id> = nodes.filter_map(|node| node.host).collect();
    Ok(engine.node_list(hosts))
}

fn host(engine: &mut Engine, call: Call) -> Fallible {
    go(engine, call, |tree, id| tree.nodes[id].host)
}
