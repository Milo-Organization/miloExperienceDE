//! "Proxy": objects that let a script decide what happens with another one.

use super::objects::Wanted;
use crate::script::names::words;
use crate::script::run::objects::{
    ACCESSOR, CONFIGURABLE, Call, ENUMERABLE, Kind, Object, Property, WRITABLE,
};
use crate::script::run::properties::{Found, Placed};
use crate::script::run::values::{Fallible, Id, Key, Value};
use crate::script::run::{Basic, Engine};
use alloc::vec::Vec;

impl Engine {
    pub(super) fn install_proxies(&mut self) {
        // This prototype is not used by anything.
        let prototype = self.plain();
        let class = self.class_for("Proxy", 2, new, prototype);
        self.object_mut(class)
            .table
            .remove(Key::Name(words::PROTOTYPE));
        self.methods(class, &[("revocable", 2, revocable)]);
    }

    /// The function of a script for something, if it has one.
    fn trap(&mut self, handler: Value, name: &str) -> Fallible<Option<Value>> {
        if matches!(handler, Value::Null) {
            let text = alloc::format!("Cannot perform '{name}' on a proxy that has been revoked");
            return self.type_error(&text);
        }
        let key = self.str_key(name);
        self.method(handler, key)
    }

    fn both(&self, id: Id) -> (Value, Value) {
        match *self.kind(Value::Object(id)) {
            Kind::Proxy(target, handler) => (target, handler),
            _ => (Value::Null, Value::Null),
        }
    }

    /// Gets a property of an object, for another one that stands for it.
    pub fn get_as(&mut self, id: Id, key: Key, receiver: Value) -> Fallible {
        match self.look_up(id, key) {
            Found::Value(value) => Ok(value),
            Found::Missing => Ok(Value::Undefined),
            Found::Getter(getter) => self.call(getter, receiver, &[]),
            Found::Proxy(proxy) => self.proxy_get(proxy, key, receiver),
        }
    }

    /// The same for a new value.
    pub fn set_as(&mut self, id: Id, key: Key, value: Value, receiver: Value) -> Fallible<bool> {
        let mut inner = receiver;
        while let Kind::Proxy(target, _) = self.kind(inner) {
            inner = *target;
        }
        if inner.object() != Some(id) {
            let placed = match self.look_up(id, key) {
                // Only functions of the first object count.
                Found::Getter(_) => self.place(id, key, value)?,
                Found::Proxy(proxy) if proxy != id => Placed::Proxy(proxy),
                _ => return self.set(receiver, key, value),
            };
            return self.finish_set(placed, key, value, receiver);
        }
        let placed = self.place(id, key, value)?;
        self.finish_set(placed, key, value, receiver)
    }

    fn finish_set(
        &mut self,
        placed: Placed,
        key: Key,
        value: Value,
        receiver: Value,
    ) -> Fallible<bool> {
        match placed {
            Placed::Done => Ok(true),
            Placed::Refused => Ok(false),
            Placed::Setter(setter) => {
                self.call(setter, receiver, &[value])?;
                Ok(true)
            }
            Placed::Proxy(proxy) => self.proxy_set(proxy, key, value, receiver),
        }
    }

    pub fn proxy_get(&mut self, id: Id, key: Key, receiver: Value) -> Fallible {
        let (target, handler) = self.both(id);
        if let Some(trap) = self.trap(handler, "get")? {
            let key = self.key_value(key);
            return self.call(trap, handler, &[target, key, receiver]);
        }
        match target {
            Value::Object(target) => self.get_as(target, key, receiver),
            _ => Ok(Value::Undefined),
        }
    }

    pub fn proxy_set(&mut self, id: Id, key: Key, value: Value, receiver: Value) -> Fallible<bool> {
        let (target, handler) = self.both(id);
        if let Some(trap) = self.trap(handler, "set")? {
            let key = self.key_value(key);
            let result = self.call(trap, handler, &[target, key, value, receiver])?;
            return Ok(self.is_true(result));
        }
        match target {
            Value::Object(target) => self.set_as(target, key, value, receiver),
            _ => Ok(false),
        }
    }

    pub fn proxy_has(&mut self, id: Id, key: Key) -> Fallible<bool> {
        let (target, handler) = self.both(id);
        if let Some(trap) = self.trap(handler, "has")? {
            let key = self.key_value(key);
            let result = self.call(trap, handler, &[target, key])?;
            return Ok(self.is_true(result));
        }
        match target {
            Value::Object(target) => self.has(target, key),
            _ => Ok(false),
        }
    }

    pub fn proxy_delete(&mut self, target: Value, handler: Value, key: Key) -> Fallible<bool> {
        if let Some(trap) = self.trap(handler, "deleteProperty")? {
            let key = self.key_value(key);
            let result = self.call(trap, handler, &[target, key])?;
            return Ok(self.is_true(result));
        }
        match target {
            Value::Object(target) => self.delete(target, key),
            _ => Ok(false),
        }
    }

    pub fn proxy_keys(&mut self, target: Value, handler: Value) -> Fallible<Vec<Key>> {
        if let Some(trap) = self.trap(handler, "ownKeys")? {
            let list = self.call(trap, handler, &[target])?;
            let mut keys = Vec::new();
            for key in self.list_of(list)? {
                keys.push(self.to_key(key)?);
            }
            return Ok(keys);
        }
        match target {
            Value::Object(target) => self.own_keys(target),
            _ => Ok(Vec::new()),
        }
    }

    pub fn proxy_describe(
        &mut self,
        target: Value,
        handler: Value,
        key: Key,
    ) -> Fallible<Option<Property>> {
        let Some(trap) = self.trap(handler, "getOwnPropertyDescriptor")? else {
            return match target {
                Value::Object(target) => self.describe(target, key),
                _ => Ok(None),
            };
        };
        let name = self.key_value(key);
        let result = self.call(trap, handler, &[target, name])?;
        if matches!(result, Value::Undefined) {
            return Ok(None);
        }
        let wanted = self.read_wanted(result)?;
        let mut property = Property {
            key,
            value: wanted.value.unwrap_or(Value::Undefined),
            flags: wanted.on,
        };
        if wanted.getter.is_some() || wanted.setter.is_some() {
            let getter = wanted.getter.unwrap_or(Value::Undefined);
            let setter = wanted.setter.unwrap_or(Value::Undefined);
            let both = Object::new(Kind::Accessor(getter, setter), None);
            property.value = Value::Object(self.heap.add_object(both));
            property.flags |= ACCESSOR;
        }
        Ok(Some(property))
    }

    pub fn proxy_define(
        &mut self,
        target: Value,
        handler: Value,
        key: Key,
        wanted: &Wanted,
    ) -> Fallible<bool> {
        let Some(trap) = self.trap(handler, "defineProperty")? else {
            return match target {
                Value::Object(target) => self.define_wanted(target, key, wanted),
                _ => Ok(false),
            };
        };
        let about = self.plain();
        for (name, value) in [
            (words::VALUE, wanted.value),
            (words::GET, wanted.getter),
            (words::SET, wanted.setter),
        ] {
            if let Some(value) = value {
                self.put_name(about, name, value);
            }
        }
        for (name, flag) in [
            (words::WRITABLE, WRITABLE),
            (words::ENUMERABLE, ENUMERABLE),
            (words::CONFIGURABLE, CONFIGURABLE),
        ] {
            if (wanted.on | wanted.off) & flag != 0 {
                self.put_name(about, name, Value::Bool(wanted.on & flag != 0));
            }
        }
        let name = self.key_value(key);
        let result = self.call(trap, handler, &[target, name, Value::Object(about)])?;
        Ok(self.is_true(result))
    }

    pub fn proxy_prototype(&mut self, target: Value, handler: Value) -> Fallible<Option<Id>> {
        if let Some(trap) = self.trap(handler, "getPrototypeOf")? {
            return Ok(self.call(trap, handler, &[target])?.object());
        }
        match target {
            Value::Object(target) => self.prototype_of(target),
            _ => Ok(None),
        }
    }
}

fn new_proxy(engine: &mut Engine, call: Call) -> Fallible {
    let (target, handler) = (call.get(engine, 0), call.get(engine, 1));
    if !matches!((target, handler), (Value::Object(_), Value::Object(_))) {
        return engine.type_error("Cannot create proxy with a non-object as target or handler");
    }
    let basic = if engine.is_function(target) {
        Basic::Function
    } else {
        Basic::Object
    };
    let prototype = engine.basic(basic);
    let id = engine.new_object(Kind::Proxy(target, handler), prototype);
    Ok(Value::Object(id))
}

fn new(engine: &mut Engine, call: Call) -> Fallible {
    if !call.is_new() {
        return engine.type_error("Constructor Proxy requires 'new'");
    }
    new_proxy(engine, call)
}

fn revocable(engine: &mut Engine, call: Call) -> Fallible {
    let proxy = new_proxy(engine, call)?;
    let revoke = engine.function("", 0, revoke);
    let revoke = engine.bind(revoke, proxy, Vec::new());
    let result = engine.plain();
    engine.put_str(result, "proxy", proxy);
    engine.put_str(result, "revoke", revoke);
    Ok(Value::Object(result))
}

fn revoke(engine: &mut Engine, call: Call) -> Fallible {
    if let Value::Object(id) = call.this
        && let Kind::Proxy(target, _) = *engine.kind(call.this)
    {
        engine.object_mut(id).kind = Kind::Proxy(target, Value::Null);
    }
    Ok(Value::Undefined)
}
