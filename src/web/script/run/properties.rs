//! Finds, changes and deletes properties.

use super::objects::{
    ACCESSOR, CONFIGURABLE, ENUMERABLE, HIDDEN, Kind, NORMAL, Object, Property, WRITABLE,
};
use super::values::{Fallible, Id, Key, Value};
use super::{Basic, Engine};
use crate::pages::tree::TOP;
use crate::script::names::{Name, words};
use alloc::string::String;
use alloc::vec::Vec;

/// What there is under a name.
#[derive(Clone, Copy)]
pub enum Found {
    Value(Value),
    /// A function that has to be asked.
    Getter(Value),
    /// The object in front of another one that decides.
    Proxy(Id),
    Missing,
}

/// What happens to a new value.
#[derive(Clone, Copy)]
pub enum Placed {
    Done,
    Setter(Value),
    Proxy(Id),
    /// It cannot change.
    Refused,
}

/// Lists do not get longer than this by setting something far behind their end.
const FARTHEST: usize = 50_000_000;

impl Engine {
    /// Makes the properties of a function that are only there when something asks.
    pub fn complete(&mut self, id: Id) {
        let Kind::Function(closure) = &mut self.object_mut(id).kind else {
            return;
        };
        if core::mem::replace(&mut closure.is_complete, true) {
            return;
        }
        let unit = self.units[closure_unit(self, id)].clone();
        let code = &unit.code;
        let name = self.name_text(code.name);
        let has_prototype = code.is_constructor || code.is_generator;
        let add = |engine: &mut Self, name, value, flags| {
            let table = &mut engine.object_mut(id).table;
            if table.find(Key::Name(name)).is_none() {
                table.add(Key::Name(name), value, flags);
            }
        };
        add(
            self,
            words::LENGTH,
            Value::Int(code.length as i32),
            CONFIGURABLE,
        );
        add(self, words::NAME, name, CONFIGURABLE);
        let prototype = Key::Name(words::PROTOTYPE);
        if has_prototype && self.object(id).table.find(prototype).is_none() {
            let basic = if code.is_generator {
                Basic::Generator
            } else {
                Basic::Object
            };
            let new = self.new_object(Kind::Plain, self.basic(basic));
            if !code.is_generator {
                let constructor = Key::Name(words::CONSTRUCTOR);
                let table = &mut self.object_mut(new).table;
                table.add(constructor, Value::Object(id), HIDDEN);
            }
            add(self, words::PROTOTYPE, Value::Object(new), WRITABLE);
        }
    }

    /// Finds a property of the object itself.
    pub fn own(&mut self, id: Id, key: Key) -> Option<Property> {
        let object = self.heap.objects.get(id.0);
        if let Some(property) = object.table.get(key) {
            return Some(*property);
        }
        let property = |value, flags| Some(Property { key, value, flags });
        match (&object.kind, key) {
            (Kind::Plain, _) => None,
            (Kind::List(items) | Kind::Given(items), Key::Index(at)) => {
                match items.get(at as usize) {
                    None | Some(Value::Hole) => None,
                    Some(&value) if object.is_frozen => property(value, ENUMERABLE),
                    Some(&value) => property(value, NORMAL),
                }
            }
            (Kind::List(items) | Kind::Given(items), Key::Name(words::LENGTH)) => {
                let is_list = matches!(object.kind, Kind::List(_)) && !object.is_frozen;
                let flags = if is_list { WRITABLE } else { 0 };
                property(Value::count(items.len()), flags)
            }
            (
                Kind::Function(closure),
                Key::Name(words::PROTOTYPE | words::NAME | words::LENGTH),
            ) if !closure.is_complete => {
                self.complete(id);
                self.object(id).table.get(key).copied()
            }
            (Kind::Wrapped(Value::Text(text)), Key::Name(words::LENGTH)) => {
                property(Value::count(self.length_of(*text)), 0)
            }
            (&Kind::Wrapped(Value::Text(text)), Key::Index(at)) => {
                let letter = self.letter(text, at as usize)?;
                Some(Property {
                    key,
                    value: letter,
                    flags: ENUMERABLE,
                })
            }
            (Kind::View(_), Key::Index(at)) => {
                let value = self.view_get(id, at as usize)?;
                Some(Property {
                    key,
                    value,
                    flags: NORMAL,
                })
            }
            (&Kind::Module(module), Key::Name(name)) => {
                let value = self.module_get(module, name)?;
                Some(Property {
                    key,
                    value,
                    flags: WRITABLE | ENUMERABLE,
                })
            }
            (Kind::Special(_), _) => self.special_own(id, key),
            _ => None,
        }
    }

    /// Finds a property of an object or of what it is made from.
    pub fn look_up(&mut self, start: Id, key: Key) -> Found {
        let mut id = start;
        // More than this is a circle.
        for _ in 0..10_000 {
            let object = self.heap.objects.get(id.0);
            if let Kind::Plain = object.kind {
                if let Some(property) = object.table.get(key) {
                    return self.found(property.value, property.flags);
                }
            } else {
                if let Kind::Proxy(..) = object.kind {
                    return Found::Proxy(id);
                }
                if let Some(property) = self.own(id, key) {
                    return self.found(property.value, property.flags);
                }
            }
            match self.heap.objects.get(id.0).prototype {
                Some(next) => id = next,
                None if start == self.global => return self.look_in_page(key),
                None => return Found::Missing,
            }
        }
        Found::Missing
    }

    /// Elements with a name for themselves are also variables.
    fn look_in_page(&mut self, key: Key) -> Found {
        let Key::Name(name) = key else {
            return Found::Missing;
        };
        let name = String::from_utf16_lossy(self.names.text(name));
        match self.page.by_id(TOP, &name) {
            Some(id) => Found::Value(self.node(Some(id))),
            None => Found::Missing,
        }
    }

    fn found(&self, value: Value, flags: u8) -> Found {
        if flags & ACCESSOR == 0 {
            return Found::Value(value);
        }
        match self.kind(value) {
            Kind::Accessor(Value::Undefined, _) => Found::Value(Value::Undefined),
            Kind::Accessor(getter, _) => Found::Getter(*getter),
            _ => Found::Missing,
        }
    }

    /// The object that has the properties of a value.
    pub fn base(&self, value: Value) -> Option<Id> {
        Some(match value {
            Value::Object(id) => id,
            Value::Text(_) => self.basic(Basic::String),
            Value::Int(_) | Value::Number(_) => self.basic(Basic::Number),
            Value::Bool(_) => self.basic(Basic::Boolean),
            Value::Symbol(_) => self.basic(Basic::Symbol),
            Value::Undefined | Value::Null | Value::Hole => return None,
        })
    }

    /// Finds a property of any value.
    pub fn find(&mut self, value: Value, key: Key) -> Fallible<Found> {
        if let Value::Text(text) = value {
            match key {
                Key::Name(words::LENGTH) => {
                    return Ok(Found::Value(Value::count(self.length_of(text))));
                }
                Key::Index(at) => {
                    if let Some(letter) = self.letter(text, at as usize) {
                        return Ok(Found::Value(letter));
                    }
                }
                _ => {}
            }
        }
        match self.base(value) {
            Some(base) => Ok(self.look_up(base, key)),
            None => {
                let name = self.key_string(key);
                let of = if matches!(value, Value::Null) {
                    "null"
                } else {
                    "undefined"
                };
                let text = alloc::format!("Cannot read properties of {of} (reading '{name}')");
                self.fail(Basic::TypeError, &text)
            }
        }
    }

    pub fn get(&mut self, value: Value, key: Key) -> Fallible {
        match self.find(value, key)? {
            Found::Value(value) => Ok(value),
            Found::Missing => Ok(Value::Undefined),
            Found::Getter(getter) => self.call(getter, value, &[]),
            Found::Proxy(proxy) => self.proxy_get(proxy, key, value),
        }
    }

    pub fn get_name(&mut self, value: Value, name: Name) -> Fallible {
        self.get(value, Key::Name(name))
    }

    pub fn get_str(&mut self, value: Value, name: &str) -> Fallible {
        let name = self.names.add_str(name);
        self.get(value, Key::Name(name))
    }

    /// Finds a function under a name, or nothing.
    pub fn method(&mut self, value: Value, key: Key) -> Fallible<Option<Value>> {
        let method = self.get(value, key)?;
        if method.is_nullish() {
            return Ok(None);
        }
        if self.is_function(method) {
            return Ok(Some(method));
        }
        let name = self.key_string(key);
        self.fail(
            Basic::TypeError,
            &alloc::format!("{name} is not a function"),
        )
    }

    /// Gives a property a new value, as far as that works without calling anything.
    pub fn place(&mut self, target: Id, key: Key, value: Value) -> Fallible<Placed> {
        let object = self.heap.objects.get_mut(target.0);
        if let Some(property) = object.table.get_mut(key) {
            if property.flags & (WRITABLE | ACCESSOR) == WRITABLE {
                property.value = value;
                return Ok(Placed::Done);
            }
            let (value, flags) = (property.value, property.flags);
            return Ok(self.setter(value, flags));
        }
        match (&mut object.kind, key) {
            (Kind::Proxy(..), _) => return Ok(Placed::Proxy(target)),
            (Kind::List(items) | Kind::Given(items), Key::Index(at)) => {
                if object.is_frozen {
                    return Ok(Placed::Refused);
                }
                let at = at as usize;
                if at < items.len() {
                    items[at] = value;
                    return Ok(Placed::Done);
                }
                if object.is_closed {
                    return Ok(Placed::Refused);
                }
                if at > items.len() + FARTHEST {
                    return self.fail(Basic::RangeError, "Invalid array length");
                }
                self.heap.new += (at + 1 - items.len()) * 16;
                items.resize(at, Value::Hole);
                items.push(value);
                return Ok(Placed::Done);
            }
            (Kind::List(_), Key::Name(words::LENGTH)) => {
                return self.set_length(target, value);
            }
            (Kind::View(_), Key::Index(at)) => {
                self.view_set(target, at as usize, value)?;
                return Ok(Placed::Done);
            }
            (Kind::Module(_), _) => return Ok(Placed::Refused),
            (Kind::Special(_), _) => {
                if self.special_place(target, key, value)? {
                    return Ok(Placed::Done);
                }
            }
            (Kind::Function(closure), Key::Name(words::PROTOTYPE | words::NAME))
                if !closure.is_complete =>
            {
                self.complete(target);
                return self.place(target, key, value);
            }
            _ => {}
        }
        // Something that it is made from may have a say.
        let object = self.heap.objects.get(target.0);
        let mut next = object.prototype;
        let is_closed = object.is_closed;
        for _ in 0..10_000 {
            let Some(id) = next else {
                break;
            };
            let object = self.heap.objects.get(id.0);
            if matches!(object.kind, Kind::Proxy(..)) {
                return Ok(Placed::Proxy(id));
            }
            if let Some(property) = object.table.get(key) {
                if property.flags & ACCESSOR != 0 {
                    return Ok(self.setter(property.value, property.flags));
                }
                if property.flags & WRITABLE == 0 {
                    return Ok(Placed::Refused);
                }
                break;
            }
            next = object.prototype;
        }
        if is_closed {
            return Ok(Placed::Refused);
        }
        self.heap.new += 32;
        self.object_mut(target).table.add(key, value, NORMAL);
        Ok(Placed::Done)
    }

    fn setter(&self, value: Value, flags: u8) -> Placed {
        if flags & ACCESSOR == 0 {
            return Placed::Refused;
        }
        match self.kind(value) {
            Kind::Accessor(_, Value::Undefined) => Placed::Refused,
            Kind::Accessor(_, setter) => Placed::Setter(*setter),
            _ => Placed::Refused,
        }
    }

    fn set_length(&mut self, id: Id, value: Value) -> Fallible<Placed> {
        let length = self.to_number(value)?;
        let count = length as u32;
        if f64::from(count) != length {
            return self.fail(Basic::RangeError, "Invalid array length");
        }
        let object = self.object_mut(id);
        if object.is_frozen {
            return Ok(Placed::Refused);
        }
        if let Some(items) = object.items_mut() {
            let count = count as usize;
            if count > items.len() + FARTHEST {
                return self.fail(Basic::RangeError, "Invalid array length");
            }
            let more = count.saturating_sub(items.len());
            items.resize(count, Value::Hole);
            self.heap.new += more * 16;
        }
        Ok(Placed::Done)
    }

    /// Gives a property a new value. Returns whether that worked.
    pub fn set(&mut self, target: Value, key: Key, value: Value) -> Fallible<bool> {
        let Value::Object(id) = target else {
            return self.set_on_simple(target, key, value);
        };
        match self.place(id, key, value)? {
            Placed::Done => Ok(true),
            Placed::Refused => Ok(false),
            Placed::Setter(setter) => {
                self.call(setter, target, &[value])?;
                Ok(true)
            }
            Placed::Proxy(proxy) => self.proxy_set(proxy, key, value, target),
        }
    }

    /// Numbers and texts keep nothing, but there can be a function for it.
    fn set_on_simple(&mut self, target: Value, key: Key, value: Value) -> Fallible<bool> {
        let Some(base) = self.base(target) else {
            let name = self.key_string(key);
            let of = if matches!(target, Value::Null) {
                "null"
            } else {
                "undefined"
            };
            let text = alloc::format!("Cannot set properties of {of} (setting '{name}')");
            return self.fail(Basic::TypeError, &text);
        };
        let mut next = Some(base);
        while let Some(id) = next {
            let object = self.object(id);
            if let Some(property) = object.table.get(key) {
                if let Placed::Setter(setter) = self.setter(property.value, property.flags) {
                    self.call(setter, target, &[value])?;
                    return Ok(true);
                }
                return Ok(false);
            }
            next = object.prototype;
        }
        Ok(false)
    }

    pub fn set_name(&mut self, target: Value, name: Name, value: Value) -> Fallible<bool> {
        self.set(target, Key::Name(name), value)
    }

    /// Makes a property of the object itself, no matter what was there.
    pub fn define(&mut self, id: Id, key: Key, value: Value, flags: u8) {
        let Object {
            table,
            kind,
            is_frozen,
            ..
        } = self.heap.objects.get_mut(id.0);
        if let (Kind::List(items) | Kind::Given(items), Key::Index(at), false) =
            (&mut *kind, key, *is_frozen)
        {
            let at = at as usize;
            // Only plain ones fit into the list.
            if flags & ACCESSOR == 0 && at <= items.len() + FARTHEST {
                table.remove(key);
                if at >= items.len() {
                    items.resize(at + 1, Value::Hole);
                }
                items[at] = value;
                return;
            }
            if let Some(item) = items.get_mut(at) {
                *item = Value::Hole;
            } else if at <= items.len() + FARTHEST {
                items.resize(at + 1, Value::Hole);
            }
        }
        if let Kind::Function(_) = kind {
            self.complete(id);
        }
        self.heap.new += 32;
        self.object_mut(id).table.set(key, value, flags);
    }

    pub fn put(&mut self, id: Id, key: Key, value: Value) {
        self.define(id, key, value, NORMAL);
    }

    pub fn put_str(&mut self, id: Id, name: &str, value: Value) {
        let name = self.names.add_str(name);
        self.define(id, Key::Name(name), value, NORMAL);
    }

    /// Makes a property with functions. One that is there already keeps its other
    /// function.
    pub fn define_accessor(
        &mut self,
        id: Id,
        key: Key,
        getter: Option<Value>,
        setter: Option<Value>,
        flags: u8,
    ) {
        let old = self.own(id, key).filter(|old| old.flags & ACCESSOR != 0);
        let old = old.map(|old| match self.kind(old.value) {
            Kind::Accessor(getter, setter) => (*getter, *setter),
            _ => (Value::Undefined, Value::Undefined),
        });
        let old = old.unwrap_or((Value::Undefined, Value::Undefined));
        let kind = Kind::Accessor(getter.unwrap_or(old.0), setter.unwrap_or(old.1));
        let both = self.heap.add_object(Object::new(kind, None));
        let flags = flags & !WRITABLE | ACCESSOR;
        self.define(id, key, Value::Object(both), flags);
    }

    /// Returns whether the property is gone now.
    pub fn delete(&mut self, id: Id, key: Key) -> Fallible<bool> {
        if let Kind::Proxy(target, handler) = *self.kind(Value::Object(id)) {
            return self.proxy_delete(target, handler, key);
        }
        let Some(property) = self.own(id, key) else {
            return Ok(true);
        };
        if property.flags & CONFIGURABLE == 0 {
            return Ok(false);
        }
        if let Kind::Special(_) = self.object(id).kind {
            self.special_delete(id, key);
        }
        let object = self.object_mut(id);
        object.table.remove(key);
        if let (Some(items), Key::Index(at)) = (object.items_mut(), key)
            && let Some(item) = items.get_mut(at as usize)
        {
            *item = Value::Hole;
        }
        Ok(true)
    }

    pub fn has(&mut self, id: Id, key: Key) -> Fallible<bool> {
        match self.look_up(id, key) {
            Found::Missing => Ok(false),
            Found::Proxy(proxy) => self.proxy_has(proxy, key),
            _ => Ok(true),
        }
    }

    /// The keys of an object itself: numbers, then names, then symbols.
    pub fn own_keys(&mut self, id: Id) -> Fallible<Vec<Key>> {
        if let Kind::Proxy(target, handler) = *self.kind(Value::Object(id)) {
            return self.proxy_keys(target, handler);
        }
        self.complete(id);
        let object = self.object(id);
        let mut keys = Vec::new();
        let mut rest = Vec::new();
        let mut symbols = Vec::new();
        let count = match &object.kind {
            Kind::List(items) | Kind::Given(items) => {
                rest.push(Key::Name(words::LENGTH));
                let items = items.iter().enumerate();
                let items = items.filter(|(_, item)| !matches!(item, Value::Hole));
                keys.extend(items.map(|(at, _)| Key::Index(at as u32)));
                0
            }
            Kind::Wrapped(Value::Text(text)) => {
                rest.push(Key::Name(words::LENGTH));
                self.length_of(*text)
            }
            Kind::View(view) => view.length,
            _ => 0,
        };
        keys.extend((0..count as u32).map(Key::Index));
        if let Kind::Module(module) = object.kind {
            keys.extend(self.module_names(module).into_iter().map(Key::Name));
        }
        if let Kind::Special(_) = self.object(id).kind {
            keys.extend(self.special_keys(id));
        }
        let object = self.object(id);
        let start = keys.len();
        for property in object.table.iter() {
            match property.key {
                Key::Index(_) => keys.push(property.key),
                Key::Name(name) if self.names.text(name).first() == Some(&0) => {}
                Key::Name(_) => rest.push(property.key),
                Key::Symbol(_) => symbols.push(property.key),
                Key::Gone => {}
            }
        }
        if keys.len() > start {
            keys.sort_unstable();
        }
        keys.extend(rest);
        keys.extend(symbols);
        Ok(keys)
    }

    /// The names of everything that loops over the object should find.
    pub fn own_names(&mut self, id: Id) -> Fallible<Vec<Key>> {
        let is_proxy = matches!(self.object(id).kind, Kind::Proxy(..));
        let mut keys = self.own_keys(id)?;
        keys.retain(|key| !matches!(key, Key::Symbol(_)));
        if is_proxy {
            let mut good = Vec::new();
            for key in keys {
                let property = self.describe(id, key)?;
                if property.is_some_and(|property| property.flags & ENUMERABLE != 0) {
                    good.push(key);
                }
            }
            return Ok(good);
        }
        keys.retain(|&key| {
            let property = self.own(id, key);
            property.is_some_and(|property| property.flags & ENUMERABLE != 0)
        });
        Ok(keys)
    }

    /// Like `own`, but also asks an object in front of another one.
    pub fn describe(&mut self, id: Id, key: Key) -> Fallible<Option<Property>> {
        if let Kind::Proxy(target, handler) = *self.kind(Value::Object(id)) {
            return self.proxy_describe(target, handler, key);
        }
        Ok(self.own(id, key))
    }

    pub fn letter(&mut self, text: super::values::TextId, at: usize) -> Option<Value> {
        if at >= self.length_of(text) {
            return None;
        }
        let unit = self.letters(text)[at];
        Some(self.units(Vec::from([unit])))
    }
}

fn closure_unit(engine: &Engine, id: Id) -> usize {
    match &engine.object(id).kind {
        Kind::Function(closure) => closure.unit as usize,
        _ => 0,
    }
}
