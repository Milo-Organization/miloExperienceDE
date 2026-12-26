//! Everything that scripts find already there.

pub mod bytes;
pub mod collections;
pub mod dates;
mod functions;
mod helpers;
mod json;
mod lists;
pub mod math;
mod numbers;
mod objects;
pub mod pattern;
mod promises;
mod proxies;
mod texts;

use super::code::Built;
use super::names::{Name, Names, words};
use super::page::Page;
use super::read::parse::STACK;
use super::run::heap::Heap;
use super::run::objects::{HIDDEN, Kind, Native, NativeFunction, Object, Table};
use super::run::promises::After;
use super::run::values::{Fallible, Id, Key, SymbolId, Value, symbols};
use super::run::{Basic, Engine};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

/// The parts that are scripts themselves.
const SCRIPTS: &[(&str, &str)] = &[
    ("start.js", include_str!("start.js")),
    ("lists.js", include_str!("lists.js")),
    ("texts.js", include_str!("texts.js")),
    ("promises.js", include_str!("promises.js")),
    ("more.js", include_str!("more.js")),
    ("languages.js", include_str!("languages.js")),
];

/// Reads the scripts of the engine. That takes a while, so it should only happen
/// once.
pub fn read_scripts(more: &[(&str, &str)]) -> Vec<(String, Built)> {
    let all = SCRIPTS.iter().chain(more).enumerate();
    all.filter_map(|(number, &(name, text))| {
        match super::build::build(text.into(), false, number as u32) {
            Ok(built) => Some((name.into(), built)),
            Err(problem) => {
                uno::println!("{name}: {} at {}", problem.text, problem.place);
                None
            }
        }
    })
    .collect()
}

/// How big the stack of a thread that reads scripts has to be.
pub const READER_STACK: usize = STACK;

impl Engine {
    /// An engine where the scripts of a page can run.
    pub fn new(scripts: &[(String, Built)], page: Page) -> Self {
        let mut engine = Self {
            heap: Heap::new(),
            names: Names::new(),
            name_texts: Vec::new(),
            symbols: Vec::new(),
            known_symbols: BTreeMap::new(),
            stack: Vec::with_capacity(4096),
            frames: Vec::new(),
            handlers: Vec::new(),
            at: 0,
            units: Vec::new(),
            modules: Vec::new(),
            basics: Vec::new(),
            global: Id(0),
            lets: Table::default(),
            jobs: VecDeque::new(),
            after: After::Nothing,
            helpers: BTreeMap::new(),
            templates: BTreeMap::new(),
            programs: BTreeMap::new(),
            patience: 1000,
            pause_at: u64::MAX,
            end_at: u64::MAX,
            is_killed: false,
            used: 0,
            depth: 0,
            lost: Vec::new(),
            messages: Vec::new(),
            clock: dates::clock(),
            page,
        };
        for _ in 0..Basic::COUNT {
            let object = engine.heap.add_object(Object::new(Kind::Plain, None));
            engine.basics.push(object);
        }
        let object = engine.basic(Basic::Object);
        for &basic in &engine.basics[1..] {
            engine.heap.objects.get_mut(basic.0).prototype = Some(object);
        }
        engine.global = engine.plain();
        for name in symbols::NAMES {
            let name = alloc::format!("Symbol.{name}");
            engine.new_symbol(&name);
        }
        engine.install(scripts);
        engine
    }

    fn install(&mut self, scripts: &[(String, Built)]) {
        let global = self.global;
        let this = Value::Object(global);
        for name in ["globalThis", "window", "self", "frames"] {
            self.set_hidden(global, name, this);
        }
        self.install_functions();
        self.install_objects();
        self.install_lists();
        self.install_texts();
        self.install_numbers();
        self.install_math();
        self.install_json();
        self.install_dates();
        self.install_collections();
        self.install_bytes();
        self.install_patterns();
        self.install_promises();
        self.install_proxies();
        let tools = self.install_helpers();
        for (name, built) in scripts {
            let first = self.link(built.clone(), name.clone(), true);
            let main = self.closure(first, None, None);
            // Every one of them is a function that wants the tools.
            let result = self.call(main, Value::Undefined, &[]);
            let result = result.and_then(|part| self.call(part, this, &[tools]));
            if let Err(error) = result {
                let text = self.describe_error(error);
                self.messages.push(alloc::format!("{name}: {text}"));
            }
        }
    }

    pub fn new_symbol(&mut self, name: &str) -> SymbolId {
        let name = self.text(name);
        self.symbols.push(name);
        SymbolId(self.symbols.len() as u32 - 1)
    }

    /// Makes a function out of one of the engine.
    pub fn native(&mut self, name: &str, length: i32, native: Native, is_class: bool) -> Value {
        let prototype = self.basic(Basic::Function);
        let id = self.new_object(Kind::Native(native, is_class), prototype);
        let name = self.text(name);
        let table = &mut self.object_mut(id).table;
        let flags = super::run::objects::CONFIGURABLE;
        table.add(Key::Name(words::LENGTH), Value::Int(length), flags);
        table.add(Key::Name(words::NAME), name, flags);
        Value::Object(id)
    }

    pub fn function(&mut self, name: &str, length: i32, function: NativeFunction) -> Value {
        self.native(name, length, Native::Function(function), false)
    }

    pub fn set_hidden(&mut self, id: Id, name: &str, value: Value) {
        let key = self.str_key(name);
        self.define(id, key, value, HIDDEN);
    }

    pub fn methods(&mut self, id: Id, list: &[(&str, i32, NativeFunction)]) {
        for &(name, length, function) in list {
            let function = self.function(name, length, function);
            self.set_hidden(id, name, function);
        }
    }

    fn getter(&mut self, id: Id, key: Key, name: &str, function: NativeFunction) {
        let name = alloc::format!("get {name}");
        let function = self.function(&name, 0, function);
        self.define_accessor(id, key, Some(function), None, HIDDEN);
    }

    fn tag(&mut self, id: Id, name: &str) {
        let name = self.text(name);
        let key = Key::Symbol(symbols::TO_STRING_TAG);
        let flags = super::run::objects::CONFIGURABLE;
        self.define(id, key, name, flags);
    }

    /// Makes a class for one of the prototypes and puts it into the window.
    fn class(&mut self, name: &str, length: i32, new: NativeFunction, basic: Basic) -> Id {
        let prototype = self.basic(basic);
        self.class_for(name, length, new, prototype)
    }

    fn class_for(&mut self, name: &str, length: i32, new: NativeFunction, prototype: Id) -> Id {
        let class = self.native(name, length, Native::Function(new), true);
        let id = class.object().unwrap_or(self.global);
        self.define(id, Key::Name(words::PROTOTYPE), Value::Object(prototype), 0);
        self.define(prototype, Key::Name(words::CONSTRUCTOR), class, HIDDEN);
        self.set_hidden(self.global, name, class);
        id
    }

    /// A new object for a class, or for one that extends it.
    fn new_for(&mut self, target: Value, basic: Basic, kind: Kind) -> Fallible {
        let prototype = self.prototype_for(target, basic)?;
        Ok(Value::Object(self.new_object(kind, prototype)))
    }

    pub fn put_name(&mut self, id: Id, name: Name, value: Value) {
        self.put(id, Key::Name(name), value);
    }
}
