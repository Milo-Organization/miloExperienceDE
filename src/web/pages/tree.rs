//! A page as a tree: the document, the elements in it, and their text.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// A name of a tag, a class and the like, as a number that is fast to compare.
pub type Atom = u64;

/// Two different names never have the same number, except by a very unlikely
/// accident, and then only a wrong style gets used.
pub const fn atom(name: &str) -> Atom {
    let bytes = name.as_bytes();
    let mut hash = 0xCBF2_9CE4_8422_2325;
    let mut place = 0;
    while place < bytes.len() {
        hash = (hash ^ bytes[place] as u64).wrapping_mul(0x0000_0100_0000_01B3);
        place += 1;
    }
    hash ^ hash >> 29
}

/// The same for names where the size of letters does not matter.
pub fn small_atom(name: &str) -> Atom {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        atom(&name.to_ascii_lowercase())
    } else {
        atom(name)
    }
}

/// Which node of a tree.
pub type Id = usize;

#[derive(Clone)]
pub struct Attribute {
    pub name: Atom,
    pub value: Box<str>,
}

#[derive(Clone)]
pub struct Element {
    pub name: Atom,
    pub attributes: Vec<Attribute>,
    /// The atom of the name that is for one element only, or zero.
    pub id: Atom,
    pub classes: Vec<Atom>,
    /// It is part of a drawing, or of XML.
    pub is_drawing: bool,
    /// How XML writes the name, or zero. This only matters to scripts that ask for it.
    pub spelling: Atom,
}

impl Element {
    pub fn new(name: Atom, is_drawing: bool) -> Self {
        Self {
            name,
            attributes: Vec::new(),
            id: 0,
            classes: Vec::new(),
            is_drawing,
            spelling: 0,
        }
    }

    /// Some attributes are also kept in a way that is faster to compare.
    pub fn refresh(&mut self) {
        self.id = self.get("id").map_or(0, |id| atom(id.trim()));
        let classes = self.get("class").unwrap_or("");
        self.classes = classes.split_ascii_whitespace().map(atom).collect();
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.get_atom(atom(name))
    }

    pub fn get_atom(&self, name: Atom) -> Option<&str> {
        let mut attributes = self.attributes.iter();
        let found = attributes.find(|attribute| attribute.name == name)?;
        Some(&found.value)
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn is(&self, name: &str) -> bool {
        self.name == atom(name)
    }
}

pub enum Content {
    /// The top of the tree.
    Document,
    Element(Element),
    Text(String),
    /// Only scripts see these.
    Comment(String),
    /// Nodes that belong together but to no element, such as those in a template.
    Fragment,
}

pub struct Node {
    pub parent: Option<Id>,
    pub first: Option<Id>,
    pub last: Option<Id>,
    pub before: Option<Id>,
    pub next: Option<Id>,
    /// A fragment that belongs to this element: what is in a template, or what
    /// gets shown in place of the children.
    pub own: Option<Id>,
    /// The element that shows this fragment in place of its children.
    pub host: Option<Id>,
    pub content: Content,
}

/// All nodes, of which the first one is the document.
pub struct Tree {
    pub nodes: Vec<Node>,
    /// The texts of all names of tags and attributes.
    pub names: BTreeMap<Atom, Box<str>>,
    /// Goes up with every change.
    pub version: u64,
}

/// The document.
pub const TOP: Id = 0;

impl Default for Tree {
    fn default() -> Self {
        let mut tree = Self {
            nodes: Vec::new(),
            names: BTreeMap::new(),
            version: 0,
        };
        tree.add(Content::Document);
        tree
    }
}

impl Tree {
    /// Makes a node that is nowhere in the tree yet.
    pub fn add(&mut self, content: Content) -> Id {
        self.nodes.push(Node {
            parent: None,
            first: None,
            last: None,
            before: None,
            next: None,
            own: None,
            host: None,
            content,
        });
        self.nodes.len() - 1
    }

    /// The number of a name, which is written like this from now on.
    pub fn name(&mut self, text: &str) -> Atom {
        let name = small_atom(text);
        self.names.entry(name).or_insert_with(|| text.into());
        name
    }

    pub fn name_text(&self, name: Atom) -> &str {
        self.names.get(&name).map_or("", |text| text)
    }

    /// The name of an element, written the way it was.
    pub fn name_of(&self, element: &Element) -> &str {
        self.name_text(match element.spelling {
            0 => element.name,
            spelling => spelling,
        })
    }

    /// Takes a node out of where it is.
    pub fn detach(&mut self, id: Id) {
        let node = &mut self.nodes[id];
        let (before, next) = (node.before.take(), node.next.take());
        let Some(parent) = node.parent.take() else {
            return;
        };
        match before {
            Some(before) => self.nodes[before].next = next,
            None => self.nodes[parent].first = next,
        }
        match next {
            Some(next) => self.nodes[next].before = before,
            None => self.nodes[parent].last = before,
        }
        self.version += 1;
    }

    /// Puts a node into another one: before one that is there, or at the end.
    pub fn put(&mut self, parent: Id, child: Id, next: Option<Id>) {
        self.detach(child);
        match next {
            Some(next) if self.nodes[next].parent == Some(parent) => self.insert(next, child),
            _ => self.append(parent, child),
        }
        self.version += 1;
    }

    /// The top of the tree that a node is in.
    pub fn top_of(&self, id: Id) -> Id {
        self.around(id).last().unwrap_or(id)
    }

    /// Is a node in the document, or in something that an element of it shows?
    pub fn is_shown(&self, id: Id) -> bool {
        let mut top = self.top_of(id);
        while let Some(host) = self.nodes[top].host {
            top = self.top_of(host);
        }
        top == TOP
    }

    /// Changes the value of an attribute, or takes it away.
    pub fn set(&mut self, id: Id, name: Atom, value: Option<&str>) {
        let Content::Element(element) = &mut self.nodes[id].content else {
            return;
        };
        let place = element.attributes.iter().position(|one| one.name == name);
        match (place, value) {
            (Some(place), Some(value)) => {
                if *element.attributes[place].value == *value {
                    return;
                }
                element.attributes[place].value = value.into();
            }
            (None, Some(value)) => element.attributes.push(Attribute {
                name,
                value: value.into(),
            }),
            (Some(place), None) => {
                element.attributes.remove(place);
            }
            (None, None) => return,
        }
        if name == atom("id") || name == atom("class") {
            element.refresh();
        }
        self.version += 1;
    }

    /// Puts a new node after everything else in another one.
    pub fn append(&mut self, parent: Id, child: Id) {
        let last = self.nodes[parent].last.replace(child);
        match last {
            Some(last) => self.nodes[last].next = Some(child),
            None => self.nodes[parent].first = Some(child),
        }
        self.nodes[child].before = last;
        self.nodes[child].parent = Some(parent);
    }

    /// Puts a new node right before another one.
    pub fn insert(&mut self, next: Id, child: Id) {
        let Some(parent) = self.nodes[next].parent else {
            return;
        };
        let before = self.nodes[next].before.replace(child);
        match before {
            Some(before) => self.nodes[before].next = Some(child),
            None => self.nodes[parent].first = Some(child),
        }
        self.nodes[child].before = before;
        self.nodes[child].next = Some(next);
        self.nodes[child].parent = Some(parent);
    }

    /// The fragment with what is in a template. Makes that if there is none yet.
    pub fn content_of(&mut self, template: Id) -> Id {
        if let Some(own) = self.nodes[template].own {
            return own;
        }
        let own = self.add(Content::Fragment);
        self.nodes[template].own = Some(own);
        own
    }

    pub fn element(&self, id: Id) -> Option<&Element> {
        match &self.nodes[id].content {
            Content::Element(element) => Some(element),
            _ => None,
        }
    }

    pub fn is(&self, id: Id, name: &str) -> bool {
        self.element(id).is_some_and(|element| element.is(name))
    }

    pub fn children(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        core::iter::successors(self.nodes[id].first, |&child| self.nodes[child].next)
    }

    /// The node itself and everything that it is in, from the inside.
    pub fn around(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        core::iter::successors(Some(id), |&node| self.nodes[node].parent)
    }

    /// The same, but goes on around the element that shows a fragment.
    pub fn around_shown(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        core::iter::successors(Some(id), |&node| {
            let node = &self.nodes[node];
            node.parent.or(node.host)
        })
    }

    /// What is on the page in a node. That can be a fragment of its own in place of
    /// the children, which then go where that fragment has slots for them.
    pub fn shown(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let node = &self.nodes[id];
        let own = node.own.filter(|&own| self.nodes[own].host.is_some());
        let given = if self.is(id, "slot") {
            self.given_to(id)
        } else {
            Vec::new()
        };
        let children = given.is_empty().then(|| self.children(own.unwrap_or(id)));
        given.into_iter().chain(children.into_iter().flatten())
    }

    /// The children of an element that go into one of its slots.
    pub fn given_to(&self, slot: Id) -> Vec<Id> {
        let Some(host) = self.nodes[self.top_of(slot)].host else {
            return Vec::new();
        };
        let name = |id: Id, name: &str| self.element(id).and_then(|e| e.get(name)).unwrap_or("");
        let wanted = name(slot, "name");
        let children = self.children(host);
        children
            .filter(|&id| match &self.nodes[id].content {
                Content::Element(_) => name(id, "slot") == wanted,
                Content::Text(_) => wanted.is_empty(),
                _ => false,
            })
            .collect()
    }

    /// Everything in a node, in the order of the page.
    pub fn inside(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        core::iter::successors(self.nodes[id].first, move |&node| self.after(node, id))
    }

    /// What comes after a node in the order of the page, as long as it is in
    /// another one.
    fn after(&self, node: Id, inside: Id) -> Option<Id> {
        if let Some(first) = self.nodes[node].first {
            return Some(first);
        }
        let mut node = node;
        while node != inside {
            if let Some(next) = self.nodes[node].next {
                return Some(next);
            }
            node = self.nodes[node].parent?;
        }
        None
    }

    /// The element before this one, with the same parent.
    pub fn element_before(&self, id: Id) -> Option<Id> {
        let mut before = self.nodes[id].before;
        while let Some(node) = before {
            if self.element(node).is_some() {
                return before;
            }
            before = self.nodes[node].before;
        }
        None
    }

    pub fn element_after(&self, id: Id) -> Option<Id> {
        let mut next = self.nodes[id].next;
        while let Some(node) = next {
            if self.element(node).is_some() {
                return next;
            }
            next = self.nodes[node].next;
        }
        None
    }

    /// The first element with a name, such as "body".
    pub fn find(&self, name: &str) -> Option<Id> {
        self.inside(TOP).find(|&node| self.is(node, name))
    }

    /// The text right in a node, exactly as it is written.
    pub fn raw_text(&self, id: Id) -> String {
        let parts = self
            .children(id)
            .filter_map(|id| match &self.nodes[id].content {
                Content::Text(text) => Some(text.as_str()),
                _ => None,
            });
        parts.collect()
    }

    /// Adds an attribute without a value, or takes it away.
    pub fn turn(&mut self, id: Id, name: &str) {
        let is_there = self.element(id).is_some_and(|element| element.has(name));
        let name = self.name(name);
        self.set(id, name, (!is_there).then_some(""));
    }

    /// All text in a node, with single spaces.
    pub fn text(&self, id: Id) -> String {
        let mut result = String::new();
        let mut has_space = false;
        for node in core::iter::once(id).chain(self.inside(id)) {
            let Content::Text(text) = &self.nodes[node].content else {
                continue;
            };
            has_space |= text.starts_with(|c: char| c.is_ascii_whitespace());
            for word in text.split_ascii_whitespace() {
                if has_space && !result.is_empty() {
                    result.push(' ');
                }
                result.push_str(word);
                has_space = true;
            }
            has_space = text.ends_with(|c: char| c.is_ascii_whitespace());
        }
        result
    }
}
