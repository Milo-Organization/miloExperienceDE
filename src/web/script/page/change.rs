//! Changes the tree of the page, and remembers who has to know about it.

use super::Tool;
use crate::pages::tree::{Atom, Content, Element, Id, atom};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::promises::Job;
use crate::script::run::values::{Fallible, Value};
use alloc::string::String;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("createElement", 2, create_element),
    ("createTextNode", 1, create_text),
    ("createComment", 1, create_comment),
    ("createDocumentFragment", 0, create_fragment),
    ("insertBefore", 2, insert_before),
    ("appendChild", 1, append_child),
    ("removeChild", 1, remove_child),
    ("remove", 0, remove),
    ("setText", 1, set_text),
    ("setData", 1, set_data),
    ("setAttribute", 2, set_attribute),
    ("removeAttribute", 1, remove_attribute),
    ("cloneNode", 1, clone_node),
    ("watch", 1, watch),
    ("records", 0, records),
    ("reactions", 0, reactions),
    ("define", 2, define),
    ("upgraded", 0, upgraded),
];

/// Something that the parts of scripts have to do after a change.
pub enum Reaction {
    /// An element of a tag that scripts give a meaning does not have it yet.
    Upgrade(Id),
    Connected(Id),
    Disconnected(Id),
    /// The name of the attribute, and its value before.
    Attribute(Id, Atom, Option<String>),
    /// A new script with its text.
    Script(Id),
}

/// What an observer gets to know.
pub enum Record {
    Attribute(Id, Atom, Option<String>),
    Text(Id, String),
    /// Where, what is new, what is gone, and the ones before and after that.
    Children(Id, Vec<Id>, Vec<Id>, Option<Id>, Option<Id>),
}

impl Engine {
    /// Writes down a change if someone wants to know.
    fn record(&mut self, record: impl FnOnce() -> Record) {
        if !self.page.is_watched {
            return;
        }
        if self.page.records.is_empty()
            && let Some(&helper) = self.helpers.get("observed")
        {
            self.jobs.push_back(Job::Call(helper));
        }
        self.page.records.push(record());
    }

    /// Lets the parts of scripts do what follows from changes.
    pub fn react(&mut self) -> Fallible<()> {
        if self.page.reactions.is_empty() {
            return Ok(());
        }
        if let Some(&helper) = self.helpers.get("react") {
            self.call(helper, Value::Undefined, &[])?;
        }
        Ok(())
    }

    /// Looks through what just came into the document.
    fn came(&mut self, id: Id) {
        let page = &mut self.page;
        let tree = &page.view.document.as_ref().unwrap_or(&page.empty).tree;
        let has_scripts = tree.names.contains_key(&atom("script"));
        let has_sheets = tree.names.contains_key(&atom("link"));
        if page.custom.is_empty() && !has_scripts && !has_sheets {
            return;
        }
        let mut todo = Vec::from([id]);
        while let Some(id) = todo.pop() {
            let node = &tree.nodes[id];
            if let Content::Element(element) = &node.content {
                if element.name == atom("script") {
                    if !page.started.contains(&id) {
                        if element.has("src") || element.get("type") == Some("module") {
                            page.wanted.push(id);
                        } else {
                            page.reactions.push(Reaction::Script(id));
                        }
                    }
                } else if element.name == atom("link") {
                    page.wanted.push(id);
                } else if page.custom.contains_key(&element.name) {
                    if !page.upgraded.contains(&id) {
                        page.reactions.push(Reaction::Upgrade(id));
                    }
                    page.reactions.push(Reaction::Connected(id));
                }
                if element.name != atom("template") {
                    todo.extend(node.own);
                }
            }
            // The first one has to be the next one.
            let start = todo.len();
            todo.extend(tree.children(id));
            todo[start..].reverse();
        }
    }

    /// The same for what is gone from it.
    fn went(&mut self, id: Id) {
        let page = &mut self.page;
        let tree = &page.view.document.as_ref().unwrap_or(&page.empty).tree;
        if let Some(focused) = page.view.focus
            && tree.around(focused).any(|node| node == id)
        {
            page.view.focus = None;
        }
        if page.upgraded.is_empty() {
            return;
        }
        let inside = core::iter::once(id).chain(tree.inside(id));
        let known = inside.filter(|id| page.upgraded.contains(id));
        page.reactions.extend(known.map(Reaction::Disconnected));
    }

    /// Takes a node out of where it is.
    pub fn take_out(&mut self, id: Id) {
        let node = &self.page.tree().nodes[id];
        let Some(parent) = node.parent else {
            return;
        };
        let (before, next) = (node.before, node.next);
        let was_shown = self.page.tree().is_shown(id);
        if was_shown {
            self.went(id);
        }
        self.page.tree_mut().detach(id);
        self.record(|| Record::Children(parent, Vec::new(), Vec::from([id]), before, next));
    }

    /// Puts a node into another one, or everything that is in it if it is a
    /// fragment.
    pub fn put_node(&mut self, parent: Id, child: Id, next: Option<Id>) {
        let tree = self.page.tree();
        let is_fragment = matches!(tree.nodes[child].content, Content::Fragment);
        let new: Vec<Id> = if is_fragment {
            tree.children(child).collect()
        } else {
            Vec::from([child])
        };
        // It can be the one that it goes in front of.
        let next = if next == Some(child) {
            tree.nodes[child].next
        } else {
            next
        };
        for &id in &new {
            if is_fragment {
                self.page.tree_mut().detach(id);
            } else {
                self.take_out(id);
            }
        }
        let tree = self.page.tree();
        let before = match next {
            Some(next) => tree.nodes[next].before,
            None => tree.nodes[parent].last,
        };
        for &id in &new {
            self.page.tree_mut().put(parent, id, next);
        }
        if self.page.tree().is_shown(parent) {
            new.iter().for_each(|&id| self.came(id));
        }
        if !new.is_empty() {
            self.record(|| Record::Children(parent, new, Vec::new(), before, next));
        }
    }

    /// Takes out everything that is in a node.
    pub fn clear_node(&mut self, id: Id) {
        let children: Vec<Id> = self.page.tree().children(id).collect();
        children.into_iter().for_each(|child| self.take_out(child));
    }

    /// Changes an attribute, or takes it away.
    pub fn change_attribute(&mut self, id: Id, name: Atom, value: Option<&str>) {
        let page = &self.page;
        let element = page.tree().element(id);
        let is_custom = page.upgraded.contains(&id)
            && element.is_some_and(|element| {
                let watched = page.custom.get(&element.name);
                watched.is_some_and(|watched| watched.contains(&name))
            });
        let wants_old = is_custom || page.is_watched;
        let old = element.and_then(|element| element.get_atom(name));
        if old.is_none() && value.is_none() {
            return;
        }
        let old = old.filter(|_| wants_old).map(String::from);
        self.page.tree_mut().set(id, name, value);
        if name == atom("src") || name == atom("srcset") || name == atom("href") {
            self.address_changed(id, name);
        }
        if is_custom {
            let reaction = Reaction::Attribute(id, name, old.clone());
            self.page.reactions.push(reaction);
        }
        self.record(|| Record::Attribute(id, name, old));
    }

    /// Pictures, scripts and sheets load when they get an address.
    fn address_changed(&mut self, id: Id, name: Atom) {
        let page = &mut self.page;
        let tree = &page.view.document.as_ref().unwrap_or(&page.empty).tree;
        let Some(element) = tree.element(id) else {
            return;
        };
        if element.is("img") {
            page.awaited.insert(id);
        } else if (element.is("script") && name == atom("src") && !page.started.contains(&id)
            || element.is("link"))
            && tree.is_shown(id)
        {
            page.wanted.push(id);
        }
    }

    pub fn change_text(&mut self, id: Id, new: String) {
        let tree = self.page.tree_mut();
        let (Content::Text(text) | Content::Comment(text)) = &mut tree.nodes[id].content else {
            return;
        };
        let old = core::mem::replace(text, new);
        tree.version += 1;
        self.record(|| Record::Text(id, old));
    }

    pub fn add_text_node(&mut self, text: String) -> Id {
        self.page.tree_mut().add(Content::Text(text))
    }

    /// Checks that a node can go somewhere.
    fn check_place(&mut self, parent: Id, child: Id) -> Fallible<()> {
        let tree = self.page.tree();
        let can_hold = matches!(
            tree.nodes[parent].content,
            Content::Element(_) | Content::Document | Content::Fragment
        );
        if !can_hold {
            return self.page_error("HierarchyRequestError", "This node cannot have children.");
        }
        if tree.around_shown(parent).any(|node| node == child) {
            let text = "The new child element contains the parent.";
            return self.page_error("HierarchyRequestError", text);
        }
        Ok(())
    }
}

/// createElement(name, isDrawing)
fn create_element(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    let is_drawing = engine.is_true(call.get(engine, 1));
    let is_fine = name.starts_with(|c: char| c.is_alphabetic())
        && !name.contains(|c: char| c.is_ascii_whitespace() || "<>/=\"'".contains(c));
    if !is_fine {
        let text = alloc::format!("The tag name provided ('{name}') is not a valid name.");
        return engine.page_error("InvalidCharacterError", &text);
    }
    let tree = engine.page.tree_mut();
    let name = if is_drawing {
        tree.name(&name)
    } else {
        tree.name(&name.to_ascii_lowercase())
    };
    let id = tree.add(Content::Element(Element::new(name, is_drawing)));
    Ok(engine.node(Some(id)))
}

fn create_text(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let id = engine.add_text_node(text);
    Ok(engine.node(Some(id)))
}

fn create_comment(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let id = engine.page.tree_mut().add(Content::Comment(text));
    Ok(engine.node(Some(id)))
}

fn create_fragment(engine: &mut Engine, _: Call) -> Fallible {
    let id = engine.page.tree_mut().add(Content::Fragment);
    Ok(engine.node(Some(id)))
}

fn insert_before(engine: &mut Engine, call: Call) -> Fallible {
    let parent = engine.node_of(call.this)?;
    let child = call.get(engine, 0);
    let Some(id) = engine.node_in(child) else {
        return engine
            .type_error("Failed to execute 'insertBefore': parameter 1 is not of type 'Node'.");
    };
    let next = engine.node_in(call.get(engine, 1));
    engine.check_place(parent, id)?;
    if next.is_some_and(|next| engine.page.tree().nodes[next].parent != Some(parent)) {
        let text =
            "The node before which the new node is to be inserted is not a child of this node.";
        return engine.page_error("NotFoundError", text);
    }
    engine.put_node(parent, id, next);
    engine.react()?;
    Ok(child)
}

fn append_child(engine: &mut Engine, call: Call) -> Fallible {
    let parent = engine.node_of(call.this)?;
    let child = call.get(engine, 0);
    let Some(id) = engine.node_in(child) else {
        return engine
            .type_error("Failed to execute 'appendChild': parameter 1 is not of type 'Node'.");
    };
    engine.check_place(parent, id)?;
    engine.put_node(parent, id, None);
    engine.react()?;
    Ok(child)
}

fn remove_child(engine: &mut Engine, call: Call) -> Fallible {
    let parent = engine.node_of(call.this)?;
    let child = call.get(engine, 0);
    let id = engine.node_of(child)?;
    if engine.page.tree().nodes[id].parent != Some(parent) {
        let text = "The node to be removed is not a child of this node.";
        return engine.page_error("NotFoundError", text);
    }
    engine.take_out(id);
    engine.react()?;
    Ok(child)
}

fn remove(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.take_out(id);
    engine.react()?;
    Ok(Value::Undefined)
}

/// Puts text in place of everything that is in a node.
fn set_text(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let text = match call.get(engine, 0) {
        Value::Null => String::new(),
        value => engine.to_string(value)?,
    };
    match engine.page.tree().nodes[id].content {
        Content::Text(_) | Content::Comment(_) => engine.change_text(id, text),
        Content::Document => {}
        _ => {
            // Most of the time there is only some text in it already.
            let node = &engine.page.tree().nodes[id];
            if let Some(first) = node.first.filter(|_| node.first == node.last)
                && !text.is_empty()
                && !engine.page.is_watched
                && matches!(engine.page.tree().nodes[first].content, Content::Text(_))
                && engine
                    .page
                    .objects
                    .get(first)
                    .is_none_or(|&object| object == 0)
            {
                engine.change_text(first, text);
                return Ok(Value::Undefined);
            }
            engine.clear_node(id);
            if !text.is_empty() {
                let new = engine.add_text_node(text);
                engine.put_node(id, new, None);
            }
            engine.react()?;
        }
    }
    Ok(Value::Undefined)
}

fn set_data(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let text = match call.get(engine, 0) {
        Value::Null => String::new(),
        value => engine.to_string(value)?,
    };
    engine.change_text(id, text);
    Ok(Value::Undefined)
}

fn set_attribute(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let is_bad = |c: char| c.is_ascii_whitespace() || "\"'>/=\0".contains(c);
    if name.is_empty() || name.contains(is_bad) {
        let text = alloc::format!("'{name}' is not a valid attribute name.");
        return engine.page_error("InvalidCharacterError", &text);
    }
    let value = engine.to_string(call.get(engine, 1))?;
    let name = engine.page.tree_mut().name(&name);
    engine.change_attribute(id, name, Some(&value));
    engine.react()?;
    Ok(Value::Undefined)
}

fn remove_attribute(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let name = engine.given_name(call.get(engine, 0))?;
    engine.change_attribute(id, name, None);
    engine.react()?;
    Ok(Value::Undefined)
}

fn clone_node(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let is_deep = engine.is_true(call.get(engine, 0));
    let new = engine.copy_node(id, is_deep);
    if !engine.page.custom.is_empty() {
        let tree = engine.page.tree();
        let inside = core::iter::once(new).chain(tree.inside(new));
        let is_custom = |id: &Id| {
            let element = tree.element(*id);
            element.is_some_and(|element| engine.page.custom.contains_key(&element.name))
        };
        let new: Vec<Reaction> = inside.filter(is_custom).map(Reaction::Upgrade).collect();
        engine.page.reactions.extend(new);
        engine.react()?;
    }
    Ok(engine.node(Some(new)))
}

impl Engine {
    fn copy_node(&mut self, id: Id, is_deep: bool) -> Id {
        let started = self.page.started.contains(&id);
        let tree = self.page.tree_mut();
        let copy = |content: &Content| match content {
            Content::Element(element) => Content::Element(element.clone()),
            Content::Text(text) => Content::Text(text.clone()),
            Content::Comment(text) => Content::Comment(text.clone()),
            Content::Document | Content::Fragment => Content::Fragment,
        };
        let content = copy(&tree.nodes[id].content);
        let top = tree.add(content);
        let mut todo: Vec<(Id, Id)> = Vec::new();
        if is_deep {
            todo.push((id, top));
        } else if tree.is(id, "template") {
            tree.nodes[top].own = Some(tree.add(Content::Fragment));
        }
        while let Some((from, to)) = todo.pop() {
            let children: Vec<Id> = tree.children(from).collect();
            for child in children {
                let content = copy(&tree.nodes[child].content);
                let new = tree.add(content);
                tree.append(to, new);
                todo.push((child, new));
            }
            // Only templates pass on what they have. The rest makes its own.
            if let Some(own) = tree.nodes[from].own
                && tree.is(from, "template")
            {
                let new = tree.add(Content::Fragment);
                tree.nodes[to].own = Some(new);
                todo.push((own, new));
            }
        }
        if started {
            self.page.started.insert(top);
        }
        top
    }
}

fn watch(engine: &mut Engine, call: Call) -> Fallible {
    engine.page.is_watched = engine.is_true(call.get(engine, 0));
    Ok(Value::Undefined)
}

/// Gives all changes since the last time, as lists: kind, node, and what belongs to
/// the kind.
fn records(engine: &mut Engine, _: Call) -> Fallible {
    let mut list = Vec::new();
    for record in core::mem::take(&mut engine.page.records) {
        let items = match record {
            Record::Attribute(id, name, old) => {
                let name: String = engine.page.tree().name_text(name).into();
                let old = old.map_or(Value::Null, |old| engine.text(&old));
                let (kind, name) = (engine.text("attributes"), engine.text(&name));
                Vec::from([kind, engine.node(Some(id)), name, old])
            }
            Record::Text(id, old) => {
                let (kind, old) = (engine.text("characterData"), engine.text(&old));
                Vec::from([kind, engine.node(Some(id)), old])
            }
            Record::Children(id, new, gone, before, next) => {
                let mut nodes = |ids: Vec<Id>| {
                    let nodes = ids.into_iter().map(|id| engine.node(Some(id))).collect();
                    engine.list(nodes)
                };
                let (new, gone) = (nodes(new), nodes(gone));
                let kind = engine.text("childList");
                let around = [engine.node(before), engine.node(next)];
                Vec::from([kind, engine.node(Some(id)), new, gone, around[0], around[1]])
            }
        };
        list.push(engine.list(items));
    }
    Ok(engine.list(list))
}

fn reactions(engine: &mut Engine, _: Call) -> Fallible {
    let mut list = Vec::new();
    for reaction in core::mem::take(&mut engine.page.reactions) {
        let (kind, id) = match &reaction {
            Reaction::Upgrade(id) => ("upgrade", *id),
            Reaction::Connected(id) => ("connected", *id),
            Reaction::Disconnected(id) => ("disconnected", *id),
            Reaction::Attribute(id, ..) => ("attribute", *id),
            Reaction::Script(id) => ("script", *id),
        };
        let mut items = Vec::from([engine.text(kind), engine.node(Some(id))]);
        if let Reaction::Attribute(_, name, old) = reaction {
            let name: String = engine.page.tree().name_text(name).into();
            items.push(engine.text(&name));
            items.push(old.map_or(Value::Null, |old| engine.text(&old)));
        }
        list.push(engine.list(items));
    }
    Ok(engine.list(list))
}

/// define(name, attributes): scripts give a tag a meaning, and watch these.
fn define(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.given_name(call.get(engine, 0))?;
    let list = call.get(engine, 1);
    let mut watched = alloc::collections::BTreeSet::new();
    for attribute in engine.list_of(list)? {
        watched.insert(engine.given_name(attribute)?);
    }
    engine.page.custom.insert(name, watched);
    Ok(Value::Undefined)
}

/// This element has the meaning of its tag now. Returns whether it already had.
fn upgraded(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    Ok((!engine.page.upgraded.insert(id)).into())
}
