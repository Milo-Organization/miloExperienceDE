//! Lists that always show how the page is now: children of a node, elements with a
//! class, the classes of an element, and values that belong to an element.

use super::{Tool, style};
use crate::pages::tree::{Atom, Id, atom, small_atom};
use crate::script::names::words;
use crate::script::run::Engine;
use crate::script::run::objects::{CONFIGURABLE, Call, ENUMERABLE, Kind, NORMAL, Object, Property};
use crate::script::run::values::{Fallible, Id as Thing, Key, Value};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("childNodes", 0, child_nodes),
    ("children", 0, children),
    ("byTag", 1, by_tag),
    ("byClass", 1, by_class),
    ("byName", 1, by_name),
    ("among", 1, among),
    ("words", 1, words_of),
    ("hasWord", 1, has_word),
    ("addWords", 1, add_words),
    ("removeWords", 1, remove_words),
    ("wordsText", 0, words_text),
    ("setWords", 1, set_words),
    ("style", 0, style_of),
    ("dataset", 0, data_of),
    ("looks", 2, looks_of),
];

/// Objects of the page that find out what they have when something asks.
pub enum Special {
    Nodes(Nodes),
    /// The words in an attribute, such as the classes.
    Words(Id, Atom),
    /// The lines in the "style" attribute.
    Style(Id),
    /// The attributes that start with "data-".
    Data(Id),
    /// How an element looks in the end, or a part of it: 0 for all of it.
    Looks(Id, u8),
}

pub struct Nodes {
    root: Id,
    what: What,
    version: u64,
    items: Vec<Value>,
}

enum What {
    /// They stay like this.
    Fixed,
    Children,
    ChildElements,
    /// Nothing means all elements.
    Tag(Option<Atom>),
    Classes(Vec<Atom>),
    /// Elements whose "name" is this.
    Named(String),
    /// Elements with one of these tags.
    Tags(Vec<Atom>),
}

impl Special {
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        if let Self::Nodes(nodes) = self {
            nodes.items.iter().for_each(|&item| add(item));
        }
    }
}

impl Engine {
    fn special(&mut self, special: Special, prototype: &str) -> Value {
        let prototype = self.page.prototypes.get(&atom(prototype)).copied();
        let object = Object::new(Kind::Special(Box::new(special)), prototype);
        Value::Object(self.heap.add_object(object))
    }

    /// A list of nodes that does not change.
    pub fn node_list(&mut self, found: Vec<Id>) -> Value {
        let items = found.into_iter().map(|id| self.node(Some(id))).collect();
        let nodes = Nodes {
            root: 0,
            what: What::Fixed,
            version: 0,
            items,
        };
        self.special(Special::Nodes(nodes), "#nodes")
    }

    fn live_list(&mut self, root: Id, what: What) -> Fallible {
        let kind = match what {
            What::Children | What::Named(_) => "#nodes",
            _ => "#elements",
        };
        let nodes = Nodes {
            root,
            what,
            version: u64::MAX,
            items: Vec::new(),
        };
        Ok(self.special(Special::Nodes(nodes), kind))
    }

    /// Finds the things in a list again if the page changed.
    fn refresh_list(&mut self, id: Thing) {
        let Kind::Special(special) = &self.heap.objects.get(id.0).kind else {
            return;
        };
        let Special::Nodes(Nodes {
            root,
            what,
            version,
            ..
        }) = &**special
        else {
            return;
        };
        let tree = self.page.tree();
        if *version == tree.version || matches!(what, What::Fixed) {
            return;
        }
        let root = *root;
        let inside = || {
            tree.inside(root)
                .filter_map(|id| Some((id, tree.element(id)?)))
        };
        let found: Vec<Id> = match what {
            What::Fixed => return,
            What::Children => tree.children(root).collect(),
            What::ChildElements => {
                let children = tree.children(root);
                children.filter(|&id| tree.element(id).is_some()).collect()
            }
            What::Tag(name) => inside()
                .filter(|(_, element)| name.is_none_or(|name| element.name == name))
                .map(|(id, _)| id)
                .collect(),
            What::Classes(classes) => inside()
                .filter(|(_, element)| classes.iter().all(|c| element.classes.contains(c)))
                .map(|(id, _)| id)
                .collect(),
            What::Named(name) => inside()
                .filter(|(_, element)| element.get("name") == Some(name))
                .map(|(id, _)| id)
                .collect(),
            What::Tags(names) => inside()
                .filter(|(_, element)| names.contains(&element.name))
                .map(|(id, _)| id)
                .collect(),
        };
        let now = tree.version;
        let found = found.into_iter().map(|id| self.node(Some(id))).collect();
        if let Kind::Special(special) = &mut self.object_mut(id).kind
            && let Special::Nodes(nodes) = &mut **special
        {
            (nodes.items, nodes.version) = (found, now);
        }
    }

    /// The things in a list of nodes, or nothing if this is something else.
    pub fn special_items(&mut self, id: Thing) -> Option<&Vec<Value>> {
        self.refresh_list(id);
        match &self.object(id).kind {
            Kind::Special(special) => match &**special {
                Special::Nodes(nodes) => Some(&nodes.items),
                _ => None,
            },
            _ => None,
        }
    }

    fn words_in(&self, id: Id, name: Atom) -> Vec<String> {
        let element = self.page.tree().element(id);
        let text = element.and_then(|element| element.get_atom(name));
        let mut words: Vec<String> = Vec::new();
        for word in text.unwrap_or("").split_ascii_whitespace() {
            if words.iter().all(|known| known != word) {
                words.push(word.into());
            }
        }
        words
    }

    /// Finds a property that an object of the page has itself.
    pub fn special_own(&mut self, id: Thing, key: Key) -> Option<Property> {
        let found = |value, flags| Some(Property { key, value, flags });
        let Kind::Special(special) = &self.object(id).kind else {
            return None;
        };
        match (&**special, key) {
            (Special::Nodes(_), Key::Index(at)) => {
                let items = self.special_items(id)?;
                found(*items.get(at as usize)?, ENUMERABLE | CONFIGURABLE)
            }
            (Special::Nodes(_), Key::Name(words::LENGTH)) => {
                let count = self.special_items(id)?.len();
                found(Value::count(count), 0)
            }
            (Special::Nodes(nodes), Key::Name(name)) => {
                // Elements can also be found by the names that they have.
                if matches!(nodes.what, What::Fixed | What::Children | What::Named(_)) {
                    return None;
                }
                let prototype = self.object(id).prototype;
                let has = |engine: &Self, thing: Option<Thing>| {
                    let mut next = thing;
                    while let Some(thing) = next {
                        let object = engine.object(thing);
                        if object.table.get(key).is_some() {
                            return true;
                        }
                        next = object.prototype;
                    }
                    false
                };
                if has(self, prototype) {
                    return None;
                }
                let name = String::from_utf16_lossy(self.names.text(name));
                let items = self.special_items(id)?.clone();
                let tree = self.page.tree();
                let item = items.into_iter().find(|&item| {
                    let element = self.node_in(item).and_then(|id| tree.element(id));
                    element.is_some_and(|element| {
                        !name.is_empty()
                            && (element.get("id") == Some(&name)
                                || element.get("name") == Some(&name))
                    })
                });
                found(item?, CONFIGURABLE)
            }
            (&Special::Words(node, name), Key::Index(at)) => {
                let word = self.words_in(node, name).into_iter().nth(at as usize)?;
                let word = self.text(&word);
                found(word, ENUMERABLE | CONFIGURABLE)
            }
            (&Special::Words(node, name), Key::Name(words::LENGTH)) => {
                found(Value::count(self.words_in(node, name).len()), 0)
            }
            (&Special::Style(node), _) => {
                let value = self.style_own(node, key)?;
                found(value, NORMAL)
            }
            (&Special::Looks(node, part), Key::Name(name)) => {
                let name = String::from_utf16_lossy(self.names.text(name));
                let name = style::line_name(&name)?;
                let value = self.look_of(node, part, &name);
                let value = self.text(&value);
                found(value, ENUMERABLE | CONFIGURABLE)
            }
            (&Special::Data(node), Key::Name(name)) => {
                let name = data_name(&String::from_utf16_lossy(self.names.text(name)))?;
                let element = self.page.tree().element(node)?;
                let value = String::from(element.get_atom(small_atom(&name))?);
                let value = self.text(&value);
                found(value, NORMAL)
            }
            _ => None,
        }
    }

    /// Changes such a property. Returns whether it was one.
    pub fn special_place(&mut self, id: Thing, key: Key, value: Value) -> Fallible<bool> {
        let Kind::Special(special) = &self.object(id).kind else {
            return Ok(false);
        };
        match (&**special, key) {
            (&Special::Style(node), Key::Name(name)) => {
                let name = String::from_utf16_lossy(self.names.text(name));
                let Some(name) = style::line_name(&name) else {
                    return Ok(false);
                };
                let value = match value {
                    Value::Null => String::new(),
                    value => self.to_string(value)?,
                };
                self.change_style(node, &name, &value, false);
                Ok(true)
            }
            (&Special::Data(node), Key::Name(name)) => {
                let name = String::from_utf16_lossy(self.names.text(name));
                let Some(name) = data_name(&name) else {
                    return Ok(false);
                };
                let value = self.to_string(value)?;
                let name = self.page.tree_mut().name(&name);
                self.change_attribute(node, name, Some(&value));
                Ok(true)
            }
            (Special::Nodes(_), Key::Index(_)) | (Special::Looks(..), Key::Name(_)) => Ok(true),
            _ => Ok(false),
        }
    }

    pub fn special_delete(&mut self, id: Thing, key: Key) {
        let Kind::Special(special) = &self.object(id).kind else {
            return;
        };
        if let (&Special::Data(node), Key::Name(name)) = (&**special, key)
            && let Some(name) = data_name(&String::from_utf16_lossy(self.names.text(name)))
        {
            self.change_attribute(node, small_atom(&name), None);
        }
    }

    /// The keys of all that.
    pub fn special_keys(&mut self, id: Thing) -> Vec<Key> {
        let Kind::Special(special) = &self.object(id).kind else {
            return Vec::new();
        };
        let count = match **special {
            Special::Nodes(_) => self.special_items(id).map_or(0, Vec::len),
            Special::Words(node, name) => self.words_in(node, name).len(),
            Special::Style(node) => self.style_count(node),
            Special::Looks(..) => 0,
            Special::Data(node) => {
                let tree = self.page.tree();
                let names = tree.element(node).map_or(Vec::new(), |element| {
                    let names = element.attributes.iter();
                    let names = names.map(|one| tree.name_text(one.name));
                    let names = names.filter_map(|name| name.strip_prefix("data-"));
                    names.map(camel).collect()
                });
                let names = names.iter();
                return names
                    .map(|name| Key::Name(self.names.add_str(name)))
                    .collect();
            }
        };
        (0..count as u32).map(Key::Index).collect()
    }

    fn words_here(&mut self, value: Value) -> Fallible<(Id, Atom)> {
        if let Kind::Special(special) = self.kind(value)
            && let Special::Words(id, name) = **special
        {
            return Ok((id, name));
        }
        self.type_error("Illegal invocation: this is not a list of words")
    }

    /// The words that a script gives, which cannot have spaces in them.
    fn given_words(&mut self, call: Call) -> Fallible<Vec<String>> {
        let mut words = Vec::new();
        for at in 0..call.count {
            let word = self.to_string(call.get(self, at))?;
            if word.is_empty() || word.contains(|c: char| c.is_ascii_whitespace()) {
                let (name, text) = if word.is_empty() {
                    (
                        "SyntaxError",
                        "The token provided must not be empty.".into(),
                    )
                } else {
                    let text = alloc::format!(
                        "The token provided ('{word}') contains HTML space characters."
                    );
                    ("InvalidCharacterError", text)
                };
                return self.page_error(name, &text);
            }
            words.push(word);
        }
        Ok(words)
    }

    fn put_words(&mut self, id: Id, name: Atom, words: &[String]) -> Fallible<()> {
        self.change_attribute(id, name, Some(&words.join(" ")));
        self.react()
    }
}

/// "somethingLikeThis" for the attribute "data-something-like-this".
fn camel(name: &str) -> String {
    let mut result = String::new();
    let mut is_big = false;
    for c in name.chars() {
        if c == '-' {
            is_big = true;
        } else if core::mem::take(&mut is_big) {
            result.push(c.to_ascii_uppercase());
        } else {
            result.push(c);
        }
    }
    result
}

fn data_name(name: &str) -> Option<String> {
    let mut result = String::from("data-");
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            result.push('-');
        }
        result.push(c.to_ascii_lowercase());
    }
    // These are methods that every object has.
    let is_method = matches!(
        name,
        "constructor" | "toString" | "valueOf" | "hasOwnProperty"
    );
    (!is_method).then_some(result)
}

fn child_nodes(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.live_list(id, What::Children)
}

fn children(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.live_list(id, What::ChildElements)
}

fn by_tag(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let name = (name != "*").then(|| small_atom(&name));
    engine.live_list(id, What::Tag(name))
}

fn by_class(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let names = engine.to_string(call.get(engine, 0))?;
    let names = names.split_ascii_whitespace().map(atom).collect();
    engine.live_list(id, What::Classes(names))
}

fn by_name(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    engine.live_list(id, What::Named(name))
}

/// All elements in a node with one of several tags.
fn among(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let names = engine.to_string(call.get(engine, 0))?;
    let names = names.split(' ').map(atom).collect();
    engine.live_list(id, What::Tags(names))
}

fn words_of(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let name = engine.given_name(call.get(engine, 0))?;
    Ok(engine.special(Special::Words(id, name), "#words"))
}

fn has_word(engine: &mut Engine, call: Call) -> Fallible {
    let (id, name) = engine.words_here(call.this)?;
    let word = engine.to_string(call.get(engine, 0))?;
    let element = engine.page.tree().element(id);
    let text = element.and_then(|element| element.get_atom(name));
    let mut words = text.unwrap_or("").split_ascii_whitespace();
    Ok(words.any(|known| known == word).into())
}

fn add_words(engine: &mut Engine, call: Call) -> Fallible {
    let (id, name) = engine.words_here(call.this)?;
    let mut words = engine.words_in(id, name);
    let count = words.len();
    for word in engine.given_words(call)? {
        if !words.contains(&word) {
            words.push(word);
        }
    }
    if words.len() != count {
        engine.put_words(id, name, &words)?;
    }
    Ok(Value::Undefined)
}

fn remove_words(engine: &mut Engine, call: Call) -> Fallible {
    let (id, name) = engine.words_here(call.this)?;
    let mut words = engine.words_in(id, name);
    let count = words.len();
    let gone = engine.given_words(call)?;
    words.retain(|word| !gone.contains(word));
    if words.len() != count {
        engine.put_words(id, name, &words)?;
    }
    Ok(Value::Undefined)
}

fn words_text(engine: &mut Engine, call: Call) -> Fallible {
    let (id, name) = engine.words_here(call.this)?;
    let element = engine.page.tree().element(id);
    let text = element.and_then(|element| element.get_atom(name));
    let text = String::from(text.unwrap_or(""));
    Ok(engine.text(&text))
}

fn set_words(engine: &mut Engine, call: Call) -> Fallible {
    let (id, name) = engine.words_here(call.this)?;
    let text = engine.to_string(call.get(engine, 0))?;
    engine.change_attribute(id, name, Some(&text));
    engine.react()?;
    Ok(Value::Undefined)
}

fn style_of(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    Ok(engine.special(Special::Style(id), "#style"))
}

fn data_of(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    Ok(engine.special(Special::Data(id), "#data"))
}

/// looks(node, part): how an element looks in the end.
fn looks_of(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.get(engine, 0))?;
    let part = match call.get(engine, 1) {
        Value::Undefined | Value::Null => 0,
        part => {
            let part = engine.to_string(part)?;
            match part.trim_start_matches(':') {
                "before" => 1,
                "after" => 2,
                _ => 0,
            }
        }
    };
    Ok(engine.special(Special::Looks(id, part), "#style"))
}
