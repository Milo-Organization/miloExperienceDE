//! Objects and their properties.

use super::Engine;
use super::generators::Generator;
use super::promises::Promise;
use super::values::{Fallible, Id, Key, ScopeId, Value};
use crate::script::library::bytes::View;
use crate::script::library::collections::Entries;
use crate::script::library::pattern::Pattern;
use crate::script::page::Special;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// What a script may do with a property.
pub const WRITABLE: u8 = 1;
pub const ENUMERABLE: u8 = 2;
pub const CONFIGURABLE: u8 = 4;
/// The value is an object with the functions that get and set it.
pub const ACCESSOR: u8 = 8;
pub const NORMAL: u8 = WRITABLE | ENUMERABLE | CONFIGURABLE;
/// How most built-in things are.
pub const HIDDEN: u8 = WRITABLE | CONFIGURABLE;

#[derive(Clone, Copy, Debug)]
pub struct Property {
    pub key: Key,
    pub value: Value,
    pub flags: u8,
}

/// The properties of an object, in the order they came.
#[derive(Default)]
pub struct Table {
    list: Vec<Property>,
    /// Where to look for a key, once there are many. Holds places plus one.
    index: Vec<u32>,
    gone: u32,
}

/// Up to this many, going through all of them is faster.
const FEW: usize = 10;

fn hash(key: Key) -> usize {
    let number = match key {
        Key::Index(index) => index ^ 0x5555_0000,
        Key::Name(name) => name,
        Key::Symbol(symbol) => symbol.0 ^ 0xAAAA_0000,
        Key::Gone => 0,
    };
    let mixed = number.wrapping_mul(0x9E37_79B1);
    (mixed ^ mixed >> 15) as usize
}

impl Table {
    pub fn find(&self, key: Key) -> Option<usize> {
        if self.index.is_empty() {
            return self.list.iter().position(|property| property.key == key);
        }
        let mask = self.index.len() - 1;
        let mut place = hash(key) & mask;
        loop {
            match self.index[place] {
                0 => return None,
                at if self.list[at as usize - 1].key == key => return Some(at as usize - 1),
                _ => place = (place + 1) & mask,
            }
        }
    }

    pub fn get(&self, key: Key) -> Option<&Property> {
        self.find(key).map(|at| &self.list[at])
    }

    pub fn get_mut(&mut self, key: Key) -> Option<&mut Property> {
        self.find(key).map(|at| &mut self.list[at])
    }

    pub fn iter(&self) -> impl Iterator<Item = &Property> {
        self.list
            .iter()
            .filter(|property| property.key != Key::Gone)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Property> {
        let list = self.list.iter_mut();
        list.filter(|property| property.key != Key::Gone)
    }

    pub fn len(&self) -> usize {
        self.list.len() - self.gone as usize
    }

    /// Adds a property that is not there yet.
    pub fn add(&mut self, key: Key, value: Value, flags: u8) {
        self.list.push(Property { key, value, flags });
        if self.index.is_empty() {
            if self.list.len() > FEW {
                self.rebuild();
            }
        } else if self.list.len() * 2 > self.index.len() {
            self.rebuild();
        } else {
            let at = self.list.len();
            self.enter(key, at);
        }
    }

    fn enter(&mut self, key: Key, at: usize) {
        let mask = self.index.len() - 1;
        let mut place = hash(key) & mask;
        while self.index[place] != 0 {
            place = (place + 1) & mask;
        }
        self.index[place] = at as u32;
    }

    fn rebuild(&mut self) {
        self.list.retain(|property| property.key != Key::Gone);
        self.gone = 0;
        self.index.clear();
        if self.list.len() > FEW {
            self.index
                .resize((self.list.len() * 4).next_power_of_two(), 0);
            for at in 0..self.list.len() {
                self.enter(self.list[at].key, at + 1);
            }
        }
    }

    pub fn set(&mut self, key: Key, value: Value, flags: u8) {
        match self.find(key) {
            Some(at) => (self.list[at].value, self.list[at].flags) = (value, flags),
            None => self.add(key, value, flags),
        }
    }

    pub fn remove(&mut self, key: Key) {
        let Some(at) = self.find(key) else {
            return;
        };
        if self.index.is_empty() {
            self.list.remove(at);
            return;
        }
        // The place in the index stays, so that others behind it are still found.
        self.list[at].key = Key::Gone;
        self.list[at].value = Value::Undefined;
        self.gone += 1;
        if self.gone as usize * 2 > self.list.len() {
            self.rebuild();
        }
    }
}

/// A function of the engine itself.
pub type NativeFunction = fn(&mut Engine, Call) -> Fallible;

/// What a function of the engine is called with. The things given are on the stack.
#[derive(Clone, Copy)]
pub struct Call {
    pub this: Value,
    pub start: usize,
    pub count: usize,
    /// Nothing if it is not used with "new".
    pub new_target: Value,
}

impl Call {
    pub fn get(self, engine: &Engine, at: usize) -> Value {
        if at < self.count {
            engine.stack[self.start + at]
        } else {
            Value::Undefined
        }
    }

    pub fn is_new(self) -> bool {
        !matches!(self.new_target, Value::Undefined)
    }
}

#[derive(Clone, Copy)]
pub enum Native {
    Function(NativeFunction),
    /// These work on the functions that run, so the engine does them itself.
    Call,
    Apply,
    Construct,
    /// "next", "throw" and "return" of generators.
    Resume(super::generators::How),
}

pub struct Closure {
    /// Which code.
    pub unit: u32,
    pub scope: Option<ScopeId>,
    /// The object that it is a method of, for "super".
    pub home: Option<Id>,
    /// What gives new objects of this class their fields.
    pub fields: Option<Id>,
    /// Its "name", "length" and "prototype" are only made when something asks.
    pub is_complete: bool,
}

pub struct Bound {
    pub function: Value,
    pub this: Value,
    pub given: Vec<Value>,
}

/// Goes over something that the engine knows.
pub struct Cursor {
    pub over: Value,
    pub at: usize,
    pub what: What,
}

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    Keys,
    Values,
    Both,
    /// The characters of a text.
    Text,
}

pub enum Kind {
    Free,
    Plain,
    List(Vec<Value>),
    /// "arguments", which is nearly a list.
    Given(Vec<Value>),
    Function(Box<Closure>),
    /// Also whether it works with "new".
    Native(Native, bool),
    Bound(Box<Bound>),
    /// What gets and what sets a property.
    Accessor(Value, Value),
    Error,
    /// A number, text or the like as an object.
    Wrapped(Value),
    Date(f64),
    Pattern(Box<Pattern>),
    Map(Box<Entries>),
    Set(Box<Entries>),
    /// These forget their keys when nothing else knows them.
    WeakMap(Box<Entries>),
    WeakSet(Box<Entries>),
    WeakRef(Value),
    Promise(Box<Promise>),
    Proxy(Value, Value),
    Cursor(Box<Cursor>),
    Generator(Box<Generator>),
    Bytes(Vec<u8>),
    View(Box<View>),
    /// All that a module gives to others.
    Module(u32),
    /// A part of the page.
    Node(u32),
    /// Something of the page that finds out what it has when something asks.
    Special(Box<Special>),
}

pub struct Object {
    pub table: Table,
    pub kind: Kind,
    pub prototype: Option<Id>,
    /// Cannot get new properties.
    pub is_closed: bool,
    /// The things in this list cannot change.
    pub is_frozen: bool,
    pub is_marked: bool,
}

impl Object {
    pub fn new(kind: Kind, prototype: Option<Id>) -> Self {
        Self {
            table: Table::default(),
            kind,
            prototype,
            is_closed: false,
            is_frozen: false,
            is_marked: false,
        }
    }

    pub fn items(&self) -> Option<&Vec<Value>> {
        match &self.kind {
            Kind::List(items) | Kind::Given(items) => Some(items),
            _ => None,
        }
    }

    pub fn items_mut(&mut self) -> Option<&mut Vec<Value>> {
        match &mut self.kind {
            Kind::List(items) | Kind::Given(items) => Some(items),
            _ => None,
        }
    }
}
