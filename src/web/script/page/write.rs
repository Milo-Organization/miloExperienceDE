//! Reads HTML into the page, and writes parts of the page as HTML.

use super::Tool;
use crate::pages::tree::{Atom, Content, Id, TOP, Tree, atom};
use crate::pages::{parse, xml};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::string::String;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("innerHTML", 0, inner),
    ("outerHTML", 0, outer),
    ("setInner", 1, set_inner),
    ("read", 2, read),
    ("write", 1, write_behind),
    ("readPage", 1, read_page),
    ("readXml", 1, read_xml),
];

/// These have no end.
const ALONE: [Atom; 14] = parse::ALONE;

fn add_escaped(to: &mut String, text: &str, is_attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => to.push_str("&amp;"),
            '\u{A0}' => to.push_str("&nbsp;"),
            '"' if is_attribute => to.push_str("&quot;"),
            '<' => to.push_str("&lt;"),
            '>' => to.push_str("&gt;"),
            c => to.push(c),
        }
    }
}

/// Writes a node with everything in it.
pub fn write(tree: &Tree, id: Id, to: &mut String, depth: usize) {
    if depth > 400 {
        return;
    }
    match &tree.nodes[id].content {
        Content::Text(text) => {
            const RAW: [Atom; 5] = [
                atom("script"),
                atom("style"),
                atom("xmp"),
                atom("iframe"),
                atom("noscript"),
            ];
            let parent = tree.nodes[id].parent.and_then(|id| tree.element(id));
            if parent.is_some_and(|parent| RAW.contains(&parent.name)) {
                to.push_str(text);
            } else {
                add_escaped(to, text, false);
            }
        }
        Content::Comment(text) => {
            to.push_str("<!--");
            to.push_str(text);
            to.push_str("-->");
        }
        Content::Document | Content::Fragment => write_inside(tree, id, to, depth),
        Content::Element(element) => {
            let name = tree.name_of(element);
            let small;
            let name = if element.is_drawing {
                name
            } else {
                small = name.to_ascii_lowercase();
                &small
            };
            to.push('<');
            to.push_str(name);
            for attribute in &element.attributes {
                to.push(' ');
                to.push_str(tree.name_text(attribute.name));
                to.push_str("=\"");
                add_escaped(to, &attribute.value, true);
                to.push('"');
            }
            to.push('>');
            if !element.is_drawing && ALONE.contains(&element.name) {
                return;
            }
            write_inside(tree, id, to, depth);
            to.push_str("</");
            to.push_str(name);
            to.push('>');
        }
    }
}

fn write_inside(tree: &Tree, id: Id, to: &mut String, depth: usize) {
    let id = match tree.nodes[id].own {
        Some(own) if tree.is(id, "template") => own,
        _ => id,
    };
    for child in tree.children(id) {
        write(tree, child, to, depth + 1);
    }
}

fn inner(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let mut text = String::new();
    write_inside(engine.page.tree(), id, &mut text, 0);
    Ok(engine.text(&text))
}

fn outer(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let mut text = String::new();
    write(engine.page.tree(), id, &mut text, 0);
    Ok(engine.text(&text))
}

impl Engine {
    /// Reads HTML that goes into an element. Scripts in it never run, unless
    /// `runs` says so.
    fn read_html(&mut self, text: &str, around: Id, runs: bool) -> Id {
        let tree = self.page.tree_mut();
        let element = tree.element(around);
        let name = element.map_or(atom("body"), |element| element.name);
        let is_drawing = element.is_some_and(|element| element.is_drawing);
        let fragment = parse::read_part(tree, text, name, is_drawing, runs);
        if !runs {
            self.keep_scripts_quiet(fragment);
        }
        fragment
    }

    /// Scripts in a fragment never run.
    fn keep_scripts_quiet(&mut self, fragment: Id) {
        let tree = self.page.tree();
        let scripts = tree.inside(fragment).filter(|&id| tree.is(id, "script"));
        let scripts: Vec<Id> = scripts.collect();
        self.page.started.extend(scripts);
    }
}

/// Puts HTML in place of everything in an element.
fn set_inner(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let text = match call.get(engine, 0) {
        Value::Null => String::new(),
        value => engine.to_string(value)?,
    };
    let tree = engine.page.tree_mut();
    let target = if tree.is(id, "template") {
        tree.content_of(id)
    } else {
        id
    };
    // A fragment reads it the way that the element around it does.
    let around = tree.nodes[id].host.unwrap_or(id);
    engine.clear_node(target);
    if !text.is_empty() {
        let fragment = engine.read_html(&text, around, false);
        engine.put_node(target, fragment, None);
    }
    engine.react()?;
    Ok(Value::Undefined)
}

/// read(text, runs): a fragment with HTML that would go into this element.
fn read(engine: &mut Engine, call: Call) -> Fallible {
    let around = engine.node_of(call.this)?;
    let text = engine.to_string(call.get(engine, 0))?;
    let runs = engine.is_true(call.get(engine, 1));
    let fragment = engine.read_html(&text, around, runs);
    Ok(engine.node(Some(fragment)))
}

/// What "document.write" does: puts HTML behind the script that runs.
fn write_behind(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let tree = engine.page.tree();
    let current = engine
        .page
        .current
        .filter(|&id| tree.nodes[id].parent.is_some());
    let Some(current) = current else {
        return Ok(Value::Undefined);
    };
    let (parent, next) = (tree.nodes[current].parent, tree.nodes[current].next);
    let fragment = engine.read_html(&text, parent.unwrap_or(TOP), true);
    let last = engine.page.tree().nodes[fragment].last;
    engine.put_node(parent.unwrap_or(TOP), fragment, next);
    // The next text goes behind this one.
    if last.is_some() {
        engine.page.current = last;
    }
    engine.react()?;
    Ok(Value::Undefined)
}

/// Reads a whole page into a fragment, for "DOMParser".
fn read_page(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let tree = engine.page.tree_mut();
    let fragment = tree.add(Content::Fragment);
    let mut other = parse::read(&text).tree;
    tree.names.append(&mut other.names);
    // The nodes come over one after the other, so that all numbers just move.
    let start = tree.nodes.len();
    let moved = |id: Option<Id>| id.map(|id| if id == TOP { fragment } else { start + id });
    for (at, mut node) in other.nodes.into_iter().enumerate() {
        node.parent = moved(node.parent);
        node.first = moved(node.first);
        node.last = moved(node.last);
        node.before = moved(node.before);
        node.next = moved(node.next);
        node.own = moved(node.own);
        node.host = moved(node.host);
        if at == TOP {
            tree.nodes[fragment].first = node.first;
            tree.nodes[fragment].last = node.last;
            node.content = Content::Fragment;
            (node.first, node.last) = (None, None);
        }
        tree.nodes.push(node);
    }
    engine.keep_scripts_quiet(fragment);
    Ok(engine.node(Some(fragment)))
}

/// Reads XML into a fragment. Returns a text if there is a problem.
fn read_xml(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    match xml::read(engine.page.tree_mut(), &text) {
        Ok(fragment) => {
            engine.keep_scripts_quiet(fragment);
            Ok(engine.node(Some(fragment)))
        }
        Err(problem) => Ok(engine.text(&problem)),
    }
}
