//! What scripts know about the page they are in, and how they change it.

mod addresses;
mod change;
mod fields;
mod find;
mod layout;
mod lists;
mod look;
mod marks;
mod nodes;
mod sounds;
mod storage;
mod streams;
mod style;
mod window;
mod write;

use super::names::Name;
use super::run::Engine;
use super::run::objects::{Kind, NativeFunction, Object};
use super::run::values::{Fallible, Id as Thing, Value};
use crate::css::select::{Selector, States};
use crate::pages::document::Document;
use crate::pages::tree::{Atom, Content, Id, Tree, atom};
use crate::window::view::View;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
pub use change::{Reaction, Record};
pub use lists::Special;
pub use storage::SharedStorage;
pub use window::{Import, Request, ScriptKind, Timer, Wish, kind_of_script};

/// The parts of the page's side that are scripts themselves.
pub const SCRIPTS: &[(&str, &str)] = &[
    ("events.js", include_str!("events.js")),
    ("nodes.js", include_str!("nodes.js")),
    ("elements.js", include_str!("elements.js")),
    ("tracks.js", include_str!("tracks.js")),
    ("media.js", include_str!("media.js")),
    ("custom.js", include_str!("custom.js")),
    ("window.js", include_str!("window.js")),
    ("network.js", include_str!("network.js")),
    ("stream.js", include_str!("stream.js")),
];

pub struct Page {
    /// The page itself, but only while its scripts run. Otherwise it is an empty
    /// one, because the window has the real one.
    pub view: Box<View>,
    empty: Box<Document>,
    /// The objects of nodes, as their numbers plus one.
    objects: Vec<u32>,
    /// What objects are made from, by the names of their tags.
    prototypes: BTreeMap<Atom, Thing>,
    /// Tags that scripts give a meaning, with the attributes they watch.
    custom: BTreeMap<Atom, BTreeSet<Atom>>,
    /// Elements that already have the meaning of their tag.
    upgraded: BTreeSet<Id>,
    pub reactions: Vec<Reaction>,
    /// Does something want to know about changes?
    pub is_watched: bool,
    pub records: Vec<Record>,
    /// Scripts that ran, or never will.
    pub started: BTreeSet<Id>,
    /// Scripts and sheets that came later and are not loaded yet.
    pub wanted: Vec<Id>,
    /// Texts that a page made itself and gave an address, for scripts.
    pub made: BTreeMap<String, String>,
    /// New scripts that have to wait for those before them.
    pub ordered: BTreeSet<Id>,
    /// The events that something listens to.
    pub heard: BTreeSet<Atom>,
    /// Something wants to know when things get other places.
    pub hears_layout: bool,
    pub timers: Vec<Timer>,
    pub next_timer: i32,
    /// Functions for the next time that the window gets drawn.
    pub frames: Vec<(i32, Value)>,
    /// Those that run now, because the window just got drawn.
    pub due: VecDeque<Value>,
    pub wishes: Vec<Wish>,
    pub requests: Vec<Request>,
    /// Requests that nobody waits for any more.
    pub stopped: Vec<i32>,
    /// Modules that running scripts ask for.
    pub imports: Vec<Import>,
    /// Pictures whose events something waits for.
    pub awaited: BTreeSet<Id>,
    /// The script that runs.
    pub script: Option<Id>,
    /// What `document.write` writes behind.
    pub current: Option<Id>,
    /// A script stopped to wait for an answer from a person or from a server.
    pub is_paused: bool,
    pub is_waiting: bool,
    /// What someone answered to a question of the page.
    pub answer: Option<bool>,
    pub is_seen: bool,
    /// When the page opened.
    pub start: u64,
    /// When someone clicked or pressed something last.
    pub acted: u64,
    /// How far the page is.
    pub state: &'static str,
    pub storage: SharedStorage,
    /// Selectors that were already read.
    selectors: BTreeMap<Name, Rc<Vec<Selector>>>,
    /// Where elements with names for one element were the last time.
    ids: BTreeMap<Atom, Id>,
    /// Names that are nowhere, in this version of the tree.
    missed: (u64, BTreeSet<(Id, Atom)>),
}

impl Default for Page {
    fn default() -> Self {
        Self {
            view: Box::new(View::empty()),
            empty: Box::new(Document::empty()),
            objects: Vec::new(),
            prototypes: BTreeMap::new(),
            custom: BTreeMap::new(),
            upgraded: BTreeSet::new(),
            reactions: Vec::new(),
            is_watched: false,
            records: Vec::new(),
            started: BTreeSet::new(),
            wanted: Vec::new(),
            made: BTreeMap::new(),
            ordered: BTreeSet::new(),
            heard: BTreeSet::new(),
            hears_layout: false,
            timers: Vec::new(),
            next_timer: 1,
            frames: Vec::new(),
            due: VecDeque::new(),
            wishes: Vec::new(),
            requests: Vec::new(),
            stopped: Vec::new(),
            imports: Vec::new(),
            awaited: BTreeSet::new(),
            script: None,
            current: None,
            is_paused: false,
            is_waiting: false,
            answer: None,
            is_seen: true,
            start: uno::uptime(),
            acted: 0,
            state: "loading",
            storage: SharedStorage::default(),
            selectors: BTreeMap::new(),
            ids: BTreeMap::new(),
            missed: (0, BTreeSet::new()),
        }
    }
}

impl Page {
    /// Everything that only the page knows.
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        let objects = self.objects.iter().filter(|&&object| object != 0);
        objects.for_each(|&object| add(Value::Object(Thing(object - 1))));
        let prototypes = self.prototypes.values();
        prototypes.for_each(|&prototype| add(Value::Object(prototype)));
        self.timers.iter().for_each(|timer| timer.roots(add));
        self.frames.iter().for_each(|&(_, function)| add(function));
        self.due.iter().for_each(|&function| add(function));
        self.imports.iter().for_each(|import| import.roots(add));
    }

    pub fn document(&self) -> &Document {
        self.view.document.as_deref().unwrap_or(&self.empty)
    }

    pub fn document_mut(&mut self) -> &mut Document {
        self.view.document.as_deref_mut().unwrap_or(&mut self.empty)
    }

    pub fn tree(&self) -> &Tree {
        &self.document().tree
    }

    pub fn tree_mut(&mut self) -> &mut Tree {
        &mut self.document_mut().tree
    }

    /// Asks something about the tree and what someone does with it. The scope is where
    /// a script searches.
    fn with_states<T>(&self, scope: Id, ask: impl FnOnce(&Tree, &States) -> T) -> T {
        let states = &self.view.states;
        // The page itself is no element, but its first one stands for it.
        let is_element = self.tree().element(scope).is_some();
        states.scope.set(is_element.then_some(scope));
        let result = ask(self.tree(), states);
        states.scope.set(None);
        result
    }

    /// Does something listen to events of this kind?
    pub fn hears(&self, kind: &str) -> bool {
        let on = alloc::format!("on{kind}");
        self.heard.contains(&atom(kind)) || self.tree().names.contains_key(&atom(&on))
    }
}

/// A function for the scripts above, with its name and how much it wants.
type Tool = (&'static str, i32, NativeFunction);

impl Engine {
    /// Gives the scripts of the page's side their tools.
    pub fn install_page(&mut self) -> Value {
        let tools = self.plain();
        for list in [
            nodes::TOOLS,
            change::TOOLS,
            fields::TOOLS,
            write::TOOLS,
            find::TOOLS,
            lists::TOOLS,
            style::TOOLS,
            layout::TOOLS,
            look::TOOLS,
            marks::TOOLS,
            sounds::TOOLS,
            streams::TOOLS,
            storage::TOOLS,
            window::TOOLS,
            addresses::TOOLS,
        ] {
            self.methods(tools, list);
        }
        Value::Object(tools)
    }

    /// The object of a node.
    pub fn node(&mut self, id: Option<Id>) -> Value {
        let Some(id) = id else {
            return Value::Null;
        };
        if let Some(&object) = self.page.objects.get(id)
            && object != 0
        {
            return Value::Object(Thing(object - 1));
        }
        let page = &self.page;
        let node = &page.tree().nodes[id];
        let find = |name: Atom| page.prototypes.get(&name).copied();
        let prototype = match &node.content {
            Content::Element(element) => {
                let own = find(element.name).filter(|_| !element.is_drawing);
                own.or_else(|| {
                    find(if element.is_drawing {
                        atom("#drawing")
                    } else if page.tree().name_text(element.name).contains('-') {
                        atom("#element")
                    } else {
                        atom("#unknown")
                    })
                })
            }
            Content::Text(_) => find(atom("#text")),
            Content::Comment(_) => find(atom("#comment")),
            Content::Document => find(atom("#document")),
            Content::Fragment if node.host.is_some() => find(atom("#shadow")),
            Content::Fragment => find(atom("#fragment")),
        };
        let object = Object::new(Kind::Node(id as u32), prototype);
        let object = self.heap.add_object(object);
        let objects = &mut self.page.objects;
        if objects.len() <= id {
            objects.resize(id + 1, 0);
        }
        objects[id] = object.0 + 1;
        Value::Object(object)
    }

    /// The node of an object, or nothing if it is something else.
    pub fn node_in(&self, value: Value) -> Option<Id> {
        match self.kind(value) {
            Kind::Node(id) => Some(*id as Id),
            _ => None,
        }
    }

    pub fn node_of(&mut self, value: Value) -> Fallible<Id> {
        match self.node_in(value) {
            Some(id) => Ok(id),
            None => self.type_error("Illegal invocation: this is not a node"),
        }
    }

    /// Throws an error of the kind that pages know from browsers.
    pub fn page_error<T>(&mut self, name: &str, text: &str) -> Fallible<T> {
        let (name, message) = (self.text(name), self.text(text));
        match self.helpers.get("failure") {
            Some(&helper) => {
                let error = self.call(helper, Value::Undefined, &[message, name])?;
                Err(error)
            }
            None => self.type_error(text),
        }
    }

    /// The name of an attribute or a tag that a script gives.
    pub fn given_name(&mut self, value: Value) -> Fallible<Atom> {
        let text = self.to_string(value)?;
        Ok(self.page.tree_mut().name(&text))
    }
}
