//! Runs scripts.

pub mod calls;
pub mod convert;
pub mod errors;
pub mod generators;
pub mod heap;
pub mod link;
pub mod loops;
pub mod modules;
pub mod objects;
pub mod operators;
pub mod promises;
pub mod properties;
pub mod steps;
pub mod turns;
pub mod values;

use super::code::Code;
use super::names::{Name, Names};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use calls::Frame;
use heap::{Heap, Letters};
use objects::{Kind, Object, Table};
use promises::{After, Job};
use values::{Id, ScopeId, SymbolId, Value};

/// Objects that the engine itself needs, nearly all of them prototypes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Basic {
    Object,
    Function,
    Array,
    String,
    Number,
    Boolean,
    Symbol,
    Error,
    TypeError,
    RangeError,
    SyntaxError,
    ReferenceError,
    Cursor,
    Generator,
    Promise,
    RegExp,
    Date,
    Map,
    Set,
    WeakMap,
    WeakSet,
    WeakRef,
    ArrayBuffer,
    DataView,
    /// The first kind of list with numbers of one size. The others come after it.
    Views,
}

impl Basic {
    pub const COUNT: usize = Self::Views as usize + 11;
}

/// A script that got read.
pub struct Source {
    pub address: String,
    pub text: Arc<str>,
    /// Where its lines start.
    pub lines: Vec<u32>,
    /// Errors do not mention it, because it belongs to the engine.
    pub is_hidden: bool,
    /// The module that it is.
    pub module: Option<u32>,
}

/// A function of a script.
pub struct Unit {
    pub code: Code,
    /// The first unit of its script, which others are counted from.
    pub first: u32,
    /// Is it the script itself?
    pub is_main: bool,
    pub source: Rc<Source>,
}

/// Where an error goes.
#[derive(Clone, Copy)]
pub struct Handler {
    /// How many functions are running then.
    pub frames: usize,
    pub to: u32,
    pub height: usize,
    pub scope: Option<ScopeId>,
}

pub struct Engine {
    pub heap: Heap,
    pub names: Names,
    /// Texts for names, as their number plus one.
    pub name_texts: Vec<u32>,
    pub symbols: Vec<Value>,
    pub known_symbols: BTreeMap<Name, SymbolId>,
    pub stack: Vec<Value>,
    pub frames: Vec<Frame>,
    pub handlers: Vec<Handler>,
    /// The next step of the function that runs.
    pub at: usize,
    pub units: Vec<Rc<Unit>>,
    pub modules: Vec<modules::Module>,
    pub basics: Vec<Id>,
    pub global: Id,
    /// Variables of whole scripts that are not properties of the window.
    pub lets: Table,
    pub jobs: VecDeque<Job>,
    pub after: After,
    /// Functions that other parts of the engine call by their names.
    pub helpers: BTreeMap<&'static str, Value>,
    /// Texts of templates: the script, the function and the place in that.
    pub templates: BTreeMap<(u32, u32, u32), Value>,
    /// Patterns that were already read, by their texts and flags.
    pub programs: BTreeMap<(Name, Name), Rc<super::library::pattern::Program>>,
    /// Steps until something looks at the time.
    pub patience: u32,
    /// When to stop for others, and when the script is hopeless, in milliseconds.
    pub pause_at: u64,
    pub end_at: u64,
    pub is_killed: bool,
    pub used: usize,
    /// How many functions of the engine wait for functions of scripts.
    pub depth: usize,
    /// Promises that failed while nothing looked at them.
    pub lost: Vec<Id>,
    /// What scripts wrote, and errors that nothing caught.
    pub messages: Vec<String>,
    pub clock: super::library::dates::Clock,
    pub page: super::page::Page,
}

impl Engine {
    /// The things given to native functions, and all that lives as long as the page.
    fn roots(&self, add: &mut dyn FnMut(Value)) {
        self.basics.iter().for_each(|&id| add(Value::Object(id)));
        add(Value::Object(self.global));
        self.symbols.iter().for_each(|&value| add(value));
        self.lets.iter().for_each(|property| add(property.value));
        self.helpers.values().for_each(|&value| add(value));
        self.templates.values().for_each(|&value| add(value));
        self.jobs.iter().for_each(|job| job.roots(add));
        self.after.roots(add);
        self.lost.iter().for_each(|&id| add(Value::Object(id)));
        self.modules.iter().for_each(|module| module.roots(add));
        self.page.roots(add);
    }

    pub fn basic(&self, basic: Basic) -> Id {
        self.basics[basic as usize]
    }

    pub fn object(&self, id: Id) -> &Object {
        self.heap.objects.get(id.0)
    }

    pub fn object_mut(&mut self, id: Id) -> &mut Object {
        self.heap.objects.get_mut(id.0)
    }

    pub fn kind(&self, value: Value) -> &Kind {
        match value {
            Value::Object(id) => &self.heap.objects.get(id.0).kind,
            _ => &Kind::Plain,
        }
    }

    pub fn new_object(&mut self, kind: Kind, prototype: Id) -> Id {
        self.heap.add_object(Object::new(kind, Some(prototype)))
    }

    /// `{}`
    pub fn plain(&mut self) -> Id {
        self.new_object(Kind::Plain, self.basic(Basic::Object))
    }

    pub fn list(&mut self, items: Vec<Value>) -> Value {
        self.heap.new += items.len() * 16;
        Value::Object(self.new_object(Kind::List(items), self.basic(Basic::Array)))
    }

    pub fn text(&mut self, text: &str) -> Value {
        let units: Vec<u16> = text.encode_utf16().collect();
        self.units(units)
    }

    pub fn units(&mut self, units: Vec<u16>) -> Value {
        match units[..] {
            // Single letters are everywhere, so they are only there once.
            [unit] if unit < 128 => {
                let name = self.names.add(&units);
                self.name_text(name)
            }
            [] => self.name_text(super::names::words::EMPTY_TEXT),
            _ => {
                let length = units.len() as u32;
                Value::Text(self.heap.add_text(Letters::Flat(units.into()), length, 0))
            }
        }
    }

    /// A copy of a text for the rest of the browser.
    pub fn string(&mut self, value: Value) -> String {
        match value {
            Value::Text(id) => String::from_utf16_lossy(&self.letters(id)),
            _ => String::new(),
        }
    }
}
