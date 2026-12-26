//! "Map", "Set" and the ones that forget.

use crate::script::run::objects::{Call, HIDDEN, Kind, What};
use crate::script::run::values::{Fallible, Key, Value, symbols};
use crate::script::run::{Basic, Engine};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// A key that can be compared quickly. Texts are the same if their names are.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Quick {
    Simple(u8),
    Int(i32),
    Number(u64),
    Text(u32),
    Symbol(u32),
    Object(u32),
}

struct Entry {
    /// Counts all that ever were in there, so that it never changes.
    number: usize,
    quick: Quick,
    key: Value,
    value: Value,
    is_gone: bool,
}

/// Keys with values, in the order they came.
#[derive(Default)]
pub struct Entries {
    list: Vec<Entry>,
    /// The numbers of the entries.
    numbers: BTreeMap<Quick, usize>,
    next: usize,
}

impl Entries {
    pub fn iter(&self) -> impl Iterator<Item = (Value, Value)> {
        let list = self.list.iter().filter(|entry| !entry.is_gone);
        list.map(|entry| (entry.key, entry.value))
    }

    /// Where the entry with a number is, or the next one after it.
    fn place(&self, number: usize) -> usize {
        // While nothing got deleted, it is right there.
        if let Some(first) = self.list.first() {
            let at = number.saturating_sub(first.number);
            if self
                .list
                .get(at)
                .is_some_and(|entry| entry.number == number)
            {
                return at;
            }
        }
        self.list.partition_point(|entry| entry.number < number)
    }

    /// The next one from a number on, and the number after it.
    pub fn next_from(&self, number: usize) -> Option<(usize, Value, Value)> {
        let rest = &self.list[self.place(number)..];
        let entry = rest.iter().find(|entry| !entry.is_gone)?;
        Some((entry.number + 1, entry.key, entry.value))
    }

    pub fn len(&self) -> usize {
        self.numbers.len()
    }

    /// Forgets keys that nothing needs any more.
    pub fn retain(&mut self, is_needed: impl Fn(Value) -> bool) {
        for entry in &mut self.list {
            if !entry.is_gone && !is_needed(entry.key) {
                entry.is_gone = true;
                self.numbers.remove(&entry.quick);
            }
        }
        self.list.retain(|entry| !entry.is_gone);
    }

    fn set(&mut self, quick: Quick, key: Value, value: Value) {
        if let Some(&number) = self.numbers.get(&quick) {
            let at = self.place(number);
            self.list[at].value = value;
            return;
        }
        self.numbers.insert(quick, self.next);
        self.list.push(Entry {
            number: self.next,
            quick,
            key,
            value,
            is_gone: false,
        });
        self.next += 1;
    }

    fn get(&self, quick: Quick) -> Option<Value> {
        let &number = self.numbers.get(&quick)?;
        Some(self.list[self.place(number)].value)
    }

    fn remove(&mut self, quick: Quick) -> bool {
        let Some(number) = self.numbers.remove(&quick) else {
            return false;
        };
        let at = self.place(number);
        let entry = &mut self.list[at];
        (entry.is_gone, entry.key, entry.value) = (true, Value::Undefined, Value::Undefined);
        if self.list.len() > self.numbers.len() * 2 + 16 {
            self.list.retain(|entry| !entry.is_gone);
        }
        true
    }

    fn clear(&mut self) {
        self.numbers.clear();
        self.list.clear();
    }
}

impl Engine {
    pub(super) fn install_collections(&mut self) {
        let map = self.basic(Basic::Map);
        let set = self.basic(Basic::Set);
        let weak_map = self.basic(Basic::WeakMap);
        let weak_set = self.basic(Basic::WeakSet);
        self.class("Map", 0, new_map, Basic::Map);
        self.class("Set", 0, new_set, Basic::Set);
        self.class("WeakMap", 0, new_weak_map, Basic::WeakMap);
        self.class("WeakSet", 0, new_weak_set, Basic::WeakSet);
        self.class("WeakRef", 1, new_weak_ref, Basic::WeakRef);
        for (id, name) in [
            (map, "Map"),
            (set, "Set"),
            (weak_map, "WeakMap"),
            (weak_set, "WeakSet"),
        ] {
            self.methods(id, &[("delete", 1, delete), ("has", 1, has)]);
            self.tag(id, name);
        }
        self.methods(map, &[("get", 1, get), ("set", 2, set_value)]);
        self.methods(weak_map, &[("get", 1, get), ("set", 2, set_value)]);
        self.methods(set, &[("add", 1, add)]);
        self.methods(weak_set, &[("add", 1, add)]);
        let weak_ref = self.basic(Basic::WeakRef);
        self.methods(weak_ref, &[("deref", 0, deref)]);
        self.tag(weak_ref, "WeakRef");
        for id in [map, set] {
            self.methods(
                id,
                &[
                    ("clear", 0, clear),
                    ("entries", 0, entries),
                    ("values", 0, values),
                ],
            );
            let key = self.str_key("size");
            self.getter(id, key, "size", size);
        }
        self.methods(map, &[("keys", 0, keys)]);
        for (id, name) in [(map, "entries"), (set, "values")] {
            let key = self.str_key(name);
            let function = self.object(id).table.get(key).map(|p| p.value);
            let function = function.unwrap_or(Value::Undefined);
            self.define(id, Key::Symbol(symbols::ITERATOR), function, HIDDEN);
        }
        let key = self.str_key("values");
        let values = self.object(set).table.get(key).map(|p| p.value);
        self.set_hidden(set, "keys", values.unwrap_or(Value::Undefined));
    }

    fn quick(&mut self, value: Value) -> Fallible<Quick> {
        Ok(match value {
            Value::Undefined | Value::Hole => Quick::Simple(0),
            Value::Null => Quick::Simple(1),
            Value::Bool(value) => Quick::Simple(2 + u8::from(value)),
            Value::Int(number) => Quick::Int(number),
            Value::Number(0.0) => Quick::Int(0),
            Value::Number(number) if number.is_nan() => Quick::Number(f64::NAN.to_bits()),
            Value::Number(number) => Quick::Number(number.to_bits()),
            Value::Text(text) => {
                self.to_key(value)?;
                Quick::Text(self.heap.texts.get(text.0).name.get())
            }
            Value::Symbol(symbol) => Quick::Symbol(symbol.0),
            Value::Object(id) => Quick::Object(id.0),
        })
    }

    fn entries(&mut self, this: Value) -> Fallible<&mut Entries> {
        let is_good = matches!(
            self.kind(this),
            Kind::Map(_) | Kind::Set(_) | Kind::WeakMap(_) | Kind::WeakSet(_)
        );
        let (Value::Object(id), true) = (this, is_good) else {
            return self.type_error("Method called on incompatible receiver");
        };
        match &mut self.object_mut(id).kind {
            Kind::Map(entries)
            | Kind::Set(entries)
            | Kind::WeakMap(entries)
            | Kind::WeakSet(entries) => Ok(entries),
            _ => unreachable!("the kind was looked at before"),
        }
    }

    fn fill_collection(&mut self, call: Call, basic: Basic, kind: Kind) -> Fallible {
        if !call.is_new() {
            return self.type_error("Constructor of a collection requires 'new'");
        }
        let new = self.new_for(call.new_target, basic, kind)?;
        let from = call.get(self, 0);
        if from.is_nullish() {
            return Ok(new);
        }
        let is_map = matches!(basic, Basic::Map | Basic::WeakMap);
        // A class that extends this can have another function for new things.
        let name = self.str_key(if is_map { "set" } else { "add" });
        let adder = self.get(new, name)?;
        let is_own = !matches!(self.kind(adder), Kind::Native(..));
        for item in self.items_of(from)? {
            let (key, value) = if is_map {
                if !matches!(item, Value::Object(_)) {
                    return self.type_error("Iterator value is not an entry object");
                }
                (
                    self.get(item, Key::Index(0))?,
                    self.get(item, Key::Index(1))?,
                )
            } else {
                (item, item)
            };
            if is_own {
                let given = [key, value];
                self.call(adder, new, if is_map { &given } else { &given[..1] })?;
            } else {
                self.put_entry(new, key, value)?;
            }
        }
        Ok(new)
    }

    fn put_entry(&mut self, this: Value, key: Value, value: Value) -> Fallible<()> {
        let is_weak = matches!(self.kind(this), Kind::WeakMap(_) | Kind::WeakSet(_));
        if is_weak && !matches!(key, Value::Object(_) | Value::Symbol(_)) {
            return self.type_error("Invalid value used as weak map key");
        }
        let key = match key {
            Value::Number(0.0) => Value::Int(0),
            key => key,
        };
        let quick = self.quick(key)?;
        self.entries(this)?.set(quick, key, value);
        self.heap.new += 80;
        Ok(())
    }

    /// Goes over a map or set for scripts of the engine.
    pub fn collection_cursor(&mut self, this: Value, what: What) -> Fallible {
        self.entries(this)?;
        Ok(self.new_cursor(this, what))
    }
}

fn new_map(engine: &mut Engine, call: Call) -> Fallible {
    engine.fill_collection(call, Basic::Map, Kind::Map(Box::default()))
}

fn new_set(engine: &mut Engine, call: Call) -> Fallible {
    engine.fill_collection(call, Basic::Set, Kind::Set(Box::default()))
}

fn new_weak_map(engine: &mut Engine, call: Call) -> Fallible {
    engine.fill_collection(call, Basic::WeakMap, Kind::WeakMap(Box::default()))
}

fn new_weak_set(engine: &mut Engine, call: Call) -> Fallible {
    engine.fill_collection(call, Basic::WeakSet, Kind::WeakSet(Box::default()))
}

fn new_weak_ref(engine: &mut Engine, call: Call) -> Fallible {
    let target = call.get(engine, 0);
    if !call.is_new() || !matches!(target, Value::Object(_) | Value::Symbol(_)) {
        return engine.type_error("WeakRef: target must be an object");
    }
    engine.new_for(call.new_target, Basic::WeakRef, Kind::WeakRef(target))
}

fn deref(engine: &mut Engine, call: Call) -> Fallible {
    match engine.kind(call.this) {
        Kind::WeakRef(target) => Ok(*target),
        _ => engine.type_error("Method called on incompatible receiver"),
    }
}

fn get(engine: &mut Engine, call: Call) -> Fallible {
    let quick = engine.quick(call.get(engine, 0))?;
    let value = engine.entries(call.this)?.get(quick);
    Ok(value.unwrap_or(Value::Undefined))
}

fn has(engine: &mut Engine, call: Call) -> Fallible {
    let quick = engine.quick(call.get(engine, 0))?;
    let has = engine.entries(call.this)?.numbers.contains_key(&quick);
    Ok(Value::Bool(has))
}

fn set_value(engine: &mut Engine, call: Call) -> Fallible {
    engine.entries(call.this)?;
    engine.put_entry(call.this, call.get(engine, 0), call.get(engine, 1))?;
    Ok(call.this)
}

fn add(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    engine.entries(call.this)?;
    engine.put_entry(call.this, value, value)?;
    Ok(call.this)
}

fn delete(engine: &mut Engine, call: Call) -> Fallible {
    let quick = engine.quick(call.get(engine, 0))?;
    let is_gone = engine.entries(call.this)?.remove(quick);
    Ok(Value::Bool(is_gone))
}

fn clear(engine: &mut Engine, call: Call) -> Fallible {
    engine.entries(call.this)?.clear();
    Ok(Value::Undefined)
}

fn size(engine: &mut Engine, call: Call) -> Fallible {
    let size = engine.entries(call.this)?.len();
    Ok(Value::count(size))
}

fn entries(engine: &mut Engine, call: Call) -> Fallible {
    engine.collection_cursor(call.this, What::Both)
}

fn keys(engine: &mut Engine, call: Call) -> Fallible {
    engine.collection_cursor(call.this, What::Keys)
}

fn values(engine: &mut Engine, call: Call) -> Fallible {
    engine.collection_cursor(call.this, What::Values)
}
