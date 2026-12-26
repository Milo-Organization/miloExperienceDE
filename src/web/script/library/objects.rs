//! "Object" and "Reflect".

use crate::script::names::words;
use crate::script::run::objects::{
    ACCESSOR, CONFIGURABLE, Call, ENUMERABLE, HIDDEN, Kind, Object, Property, WRITABLE,
};
use crate::script::run::values::{Fallible, Id, Key, Value, symbols};
use crate::script::run::{Basic, Engine};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What a script wants a property to be. Things it does not mention stay as they are.
#[derive(Default)]
pub struct Wanted {
    pub value: Option<Value>,
    pub getter: Option<Value>,
    pub setter: Option<Value>,
    pub on: u8,
    pub off: u8,
}

impl Engine {
    pub(super) fn install_objects(&mut self) {
        let prototype = self.basic(Basic::Object);
        let class = self.class("Object", 1, new_object, Basic::Object);
        self.methods(
            class,
            &[
                ("assign", 2, assign),
                ("create", 2, create),
                ("defineProperty", 3, define_property),
                ("defineProperties", 2, define_properties),
                ("entries", 1, entries),
                ("freeze", 1, freeze),
                ("getOwnPropertyDescriptor", 2, descriptor),
                ("getOwnPropertyDescriptors", 1, descriptors),
                ("getOwnPropertyNames", 1, property_names),
                ("getOwnPropertySymbols", 1, property_symbols),
                ("getPrototypeOf", 1, get_prototype),
                ("hasOwn", 2, has_own),
                ("is", 2, is_identical),
                ("isExtensible", 1, is_extensible),
                ("isFrozen", 1, is_frozen),
                ("isSealed", 1, is_sealed),
                ("keys", 1, keys),
                ("preventExtensions", 1, close),
                ("seal", 1, seal),
                ("setPrototypeOf", 2, set_prototype),
                ("values", 1, values),
            ],
        );
        self.methods(
            prototype,
            &[
                ("hasOwnProperty", 1, has_own_property),
                ("isPrototypeOf", 1, is_prototype_of),
                ("propertyIsEnumerable", 1, is_enumerable),
                ("toLocaleString", 0, local_text),
                ("toString", 0, object_text),
                ("valueOf", 0, own_value),
                ("__defineGetter__", 2, define_getter),
                ("__defineSetter__", 2, define_setter),
            ],
        );
        let getter = self.function("get __proto__", 0, own_prototype);
        let setter = self.function("set __proto__", 1, set_own_prototype);
        let key = Key::Name(words::PROTO);
        self.define_accessor(prototype, key, Some(getter), Some(setter), HIDDEN);
        let reflect = self.plain();
        self.methods(
            reflect,
            &[
                ("defineProperty", 3, reflect_define),
                ("deleteProperty", 2, reflect_delete),
                ("get", 2, reflect_get),
                ("getOwnPropertyDescriptor", 2, descriptor),
                ("getPrototypeOf", 1, get_prototype),
                ("has", 2, reflect_has),
                ("isExtensible", 1, is_extensible),
                ("ownKeys", 1, reflect_keys),
                ("preventExtensions", 1, reflect_close),
                ("set", 3, reflect_set),
                ("setPrototypeOf", 2, reflect_set_prototype),
            ],
        );
        use crate::script::run::objects::Native;
        let apply = self.native("apply", 3, Native::Function(reflect_apply), false);
        self.set_hidden(reflect, "apply", apply);
        let construct = self.native("construct", 2, Native::Construct, false);
        self.set_hidden(reflect, "construct", construct);
        self.tag(reflect, "Reflect");
        self.set_hidden(self.global, "Reflect", Value::Object(reflect));
    }

    pub fn read_wanted(&mut self, value: Value) -> Fallible<Wanted> {
        let Value::Object(id) = value else {
            return self.type_error("Property description must be an object");
        };
        let mut wanted = Wanted::default();
        for (name, flag) in [
            (words::ENUMERABLE, ENUMERABLE),
            (words::CONFIGURABLE, CONFIGURABLE),
            (words::WRITABLE, WRITABLE),
        ] {
            if self.has(id, Key::Name(name))? {
                let is_on = self.get_name(value, name)?;
                if self.is_true(is_on) {
                    wanted.on |= flag;
                } else {
                    wanted.off |= flag;
                }
            }
        }
        if self.has(id, Key::Name(words::VALUE))? {
            wanted.value = Some(self.get_name(value, words::VALUE)?);
        }
        for (name, is_getter) in [(words::GET, true), (words::SET, false)] {
            if self.has(id, Key::Name(name))? {
                let function = self.get_name(value, name)?;
                if !matches!(function, Value::Undefined) && !self.is_function(function) {
                    return self.type_error("Getter and setter must be functions");
                }
                let to = if is_getter {
                    &mut wanted.getter
                } else {
                    &mut wanted.setter
                };
                *to = Some(function);
            }
        }
        if (wanted.getter.is_some() || wanted.setter.is_some()) && wanted.value.is_some() {
            return self.type_error("A property cannot both have accessors and a value");
        }
        Ok(wanted)
    }

    /// Changes a property as wanted. Returns whether that is allowed.
    pub fn define_wanted(&mut self, id: Id, key: Key, wanted: &Wanted) -> Fallible<bool> {
        if let Kind::Proxy(target, handler) = *self.kind(Value::Object(id)) {
            return self.proxy_define(target, handler, key, wanted);
        }
        let old = self.own(id, key);
        if old.is_none() && self.object(id).is_closed {
            return Ok(false);
        }
        let has_functions = wanted.getter.is_some() || wanted.setter.is_some();
        if let Some(old) = old
            && old.flags & CONFIGURABLE == 0
        {
            let changes = has_functions
                || wanted.on & (CONFIGURABLE | WRITABLE) & !old.flags != 0
                || (wanted.on | wanted.off) & ENUMERABLE != 0
                    && wanted.on & ENUMERABLE != old.flags & ENUMERABLE;
            if changes {
                return Ok(false);
            }
            if let Some(value) = wanted.value
                && old.flags & WRITABLE == 0
                && !self.is_identical(value, old.value, true)
            {
                return Ok(false);
            }
        }
        let old_flags = old.map_or(0, |old| old.flags);
        let flags = old_flags & !wanted.off | wanted.on;
        if has_functions {
            self.define_accessor(id, key, wanted.getter, wanted.setter, flags);
            return Ok(true);
        }
        if old_flags & ACCESSOR != 0 && wanted.value.is_none() && wanted.on & WRITABLE == 0 {
            let value = old.map_or(Value::Undefined, |old| old.value);
            self.define(id, key, value, flags);
            return Ok(true);
        }
        let old_value = old
            .filter(|old| old.flags & ACCESSOR == 0)
            .map(|old| old.value);
        let value = wanted.value.or(old_value).unwrap_or(Value::Undefined);
        if key == Key::Name(words::LENGTH) && matches!(self.object(id).kind, Kind::List(_)) {
            self.place(id, key, value)?;
            return Ok(true);
        }
        self.define(id, key, value, flags & !ACCESSOR);
        Ok(true)
    }

    /// Describes a property for a script.
    pub fn describe_property(&mut self, property: Property) -> Value {
        let id = self.plain();
        if property.flags & ACCESSOR != 0 {
            let both = match self.kind(property.value) {
                Kind::Accessor(getter, setter) => (*getter, *setter),
                _ => (Value::Undefined, Value::Undefined),
            };
            self.put_name(id, words::GET, both.0);
            self.put_name(id, words::SET, both.1);
        } else {
            self.put_name(id, words::VALUE, property.value);
            let is_writable = property.flags & WRITABLE != 0;
            self.put_name(id, words::WRITABLE, Value::Bool(is_writable));
        }
        let is_enumerable = property.flags & ENUMERABLE != 0;
        self.put_name(id, words::ENUMERABLE, Value::Bool(is_enumerable));
        let is_configurable = property.flags & CONFIGURABLE != 0;
        self.put_name(id, words::CONFIGURABLE, Value::Bool(is_configurable));
        Value::Object(id)
    }

    fn change_prototype(&mut self, id: Id, prototype: Value) -> Fallible<bool> {
        let prototype = match prototype {
            Value::Object(id) => Some(id),
            Value::Null => None,
            _ => return self.type_error("Object prototype may only be an Object or null"),
        };
        if self.object(id).prototype == prototype {
            return Ok(true);
        }
        let mut next = prototype;
        while let Some(at) = next {
            if at == id {
                return self.type_error("Cyclic __proto__ value");
            }
            next = self.object(at).prototype;
        }
        let object = self.object_mut(id);
        if object.is_closed {
            return Ok(false);
        }
        object.prototype = prototype;
        Ok(true)
    }

    fn target(&mut self, call: Call) -> Fallible<Id> {
        match call.get(self, 0) {
            Value::Object(id) => Ok(id),
            _ => self.type_error("Reflect needs an object"),
        }
    }

    /// The key in the second thing given.
    fn second_key(&mut self, call: Call) -> Fallible<Key> {
        let key = call.get(self, 1);
        self.to_key(key)
    }
}

fn new_object(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let is_own = matches!((call.new_target, engine.basic(Basic::Object)), (Value::Object(target), object)
        if engine.object(object).table.get(Key::Name(words::CONSTRUCTOR)).is_some_and(|c| c.value.object() != Some(target)));
    if is_own {
        return engine.new_for(call.new_target, Basic::Object, Kind::Plain);
    }
    if value.is_nullish() {
        return Ok(Value::Object(engine.plain()));
    }
    engine.to_object(value).map(Value::Object)
}

fn assign(engine: &mut Engine, call: Call) -> Fallible {
    let target = engine.to_object(call.get(engine, 0))?;
    for at in 1..call.count {
        let from = call.get(engine, at);
        if from.is_nullish() {
            continue;
        }
        let id = engine.to_object(from)?;
        for key in engine.own_keys(id)? {
            let property = engine.describe(id, key)?;
            if property.is_some_and(|property| property.flags & ENUMERABLE != 0) {
                let value = engine.get(Value::Object(id), key)?;
                if !engine.set(Value::Object(target), key, value)? {
                    return engine.type_error("Cannot assign to read only property of object");
                }
            }
        }
    }
    Ok(Value::Object(target))
}

fn create(engine: &mut Engine, call: Call) -> Fallible {
    let prototype = match call.get(engine, 0) {
        Value::Object(id) => Some(id),
        Value::Null => None,
        _ => return engine.type_error("Object prototype may only be an Object or null"),
    };
    let id = engine.heap.add_object(Object::new(Kind::Plain, prototype));
    let properties = call.get(engine, 1);
    if !matches!(properties, Value::Undefined) {
        define_all(engine, id, properties)?;
    }
    Ok(Value::Object(id))
}

fn define_all(engine: &mut Engine, id: Id, properties: Value) -> Fallible<()> {
    let from = engine.to_object(properties)?;
    let mut all = Vec::new();
    for key in engine.own_keys(from)? {
        let property = engine.describe(from, key)?;
        if property.is_some_and(|property| property.flags & ENUMERABLE != 0) {
            let wanted = engine.get(Value::Object(from), key)?;
            all.push((key, engine.read_wanted(wanted)?));
        }
    }
    for (key, wanted) in all {
        define_or_fail(engine, id, key, &wanted)?;
    }
    Ok(())
}

fn define_or_fail(engine: &mut Engine, id: Id, key: Key, wanted: &Wanted) -> Fallible<()> {
    if engine.define_wanted(id, key, wanted)? {
        return Ok(());
    }
    let name = engine.key_string(key);
    engine.type_error(&format!("Cannot redefine property: {name}"))
}

fn define_property(engine: &mut Engine, call: Call) -> Fallible {
    let Value::Object(id) = call.get(engine, 0) else {
        return engine.type_error("Object.defineProperty called on non-object");
    };
    let key = engine.second_key(call)?;
    let wanted = engine.read_wanted(call.get(engine, 2))?;
    define_or_fail(engine, id, key, &wanted)?;
    Ok(Value::Object(id))
}

fn define_properties(engine: &mut Engine, call: Call) -> Fallible {
    let Value::Object(id) = call.get(engine, 0) else {
        return engine.type_error("Object.defineProperties called on non-object");
    };
    define_all(engine, id, call.get(engine, 1))?;
    Ok(Value::Object(id))
}

fn define_getter(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.this)?;
    let key = engine.to_key(call.get(engine, 0))?;
    let flags = ENUMERABLE | CONFIGURABLE;
    engine.define_accessor(id, key, Some(call.get(engine, 1)), None, flags);
    Ok(Value::Undefined)
}

fn define_setter(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.this)?;
    let key = engine.to_key(call.get(engine, 0))?;
    let flags = ENUMERABLE | CONFIGURABLE;
    engine.define_accessor(id, key, None, Some(call.get(engine, 1)), flags);
    Ok(Value::Undefined)
}

fn keys(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let keys = engine.own_names(id)?;
    let keys = keys.into_iter().map(|key| engine.key_value(key)).collect();
    Ok(engine.list(keys))
}

fn values(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let mut values = Vec::new();
    for key in engine.own_names(id)? {
        values.push(engine.get(Value::Object(id), key)?);
    }
    Ok(engine.list(values))
}

fn entries(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let mut entries = Vec::new();
    for key in engine.own_names(id)? {
        let value = engine.get(Value::Object(id), key)?;
        let pair = Vec::from([engine.key_value(key), value]);
        entries.push(engine.list(pair));
    }
    Ok(engine.list(entries))
}

fn restrict(engine: &mut Engine, value: Value, is_frozen: bool) -> Value {
    let Value::Object(id) = value else {
        return value;
    };
    engine.complete(id);
    let object = engine.object_mut(id);
    object.is_closed = true;
    object.is_frozen |= is_frozen;
    for property in object.table.iter_mut() {
        property.flags &= !CONFIGURABLE;
        if is_frozen && property.flags & ACCESSOR == 0 {
            property.flags &= !WRITABLE;
        }
    }
    value
}

fn freeze(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    Ok(restrict(engine, value, true))
}

fn seal(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    Ok(restrict(engine, value, false))
}

fn close(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    if let Value::Object(id) = value {
        engine.object_mut(id).is_closed = true;
    }
    Ok(value)
}

fn is_restricted(engine: &Engine, value: Value, flags: u8) -> Value {
    let Value::Object(id) = value else {
        return Value::Bool(true);
    };
    let object = engine.object(id);
    let is_open = object.items().is_some_and(|items| !items.is_empty()) && !object.is_frozen;
    let mut properties = object.table.iter();
    let is_free = properties.any(|property| {
        let flags = if property.flags & ACCESSOR != 0 {
            flags & !WRITABLE
        } else {
            flags
        };
        property.flags & flags != 0
    });
    Value::Bool(object.is_closed && !is_open && !is_free)
}

fn is_frozen(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    Ok(is_restricted(engine, value, CONFIGURABLE | WRITABLE))
}

fn is_sealed(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    Ok(is_restricted(engine, value, CONFIGURABLE))
}

fn is_extensible(engine: &mut Engine, call: Call) -> Fallible {
    Ok(Value::Bool(match call.get(engine, 0) {
        Value::Object(id) => match *engine.kind(Value::Object(id)) {
            Kind::Proxy(Value::Object(target), _) => !engine.object(target).is_closed,
            _ => !engine.object(id).is_closed,
        },
        _ => false,
    }))
}

fn descriptor(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let key = engine.second_key(call)?;
    let property = engine.describe(id, key)?;
    Ok(property.map_or(Value::Undefined, |p| engine.describe_property(p)))
}

fn descriptors(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let all = engine.plain();
    for key in engine.own_keys(id)? {
        if let Some(property) = engine.describe(id, key)? {
            let property = engine.describe_property(property);
            engine.put(all, key, property);
        }
    }
    Ok(Value::Object(all))
}

fn property_names(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let keys = engine.own_keys(id)?.into_iter();
    let keys = keys.filter(|key| !matches!(key, Key::Symbol(_)));
    let names = keys.map(|key| engine.key_value(key)).collect();
    Ok(engine.list(names))
}

fn property_symbols(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let keys = engine.own_keys(id)?.into_iter();
    let keys = keys.filter(|key| matches!(key, Key::Symbol(_)));
    let symbols = keys.map(|key| engine.key_value(key)).collect();
    Ok(engine.list(symbols))
}

fn get_prototype(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    Ok(Value::from(engine.prototype_of(id)?))
}

fn set_prototype(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    if let Value::Object(id) = value
        && !engine.change_prototype(id, call.get(engine, 1))?
    {
        return engine.type_error("#<Object> is not extensible");
    }
    Ok(value)
}

fn own_prototype(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.this)?;
    Ok(Value::from(engine.prototype_of(id)?))
}

fn set_own_prototype(engine: &mut Engine, call: Call) -> Fallible {
    let prototype = call.get(engine, 0);
    if let Value::Object(id) = call.this
        && matches!(prototype, Value::Object(_) | Value::Null)
    {
        engine.change_prototype(id, prototype)?;
    }
    Ok(Value::Undefined)
}

fn has_own(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.get(engine, 0))?;
    let key = engine.second_key(call)?;
    Ok(Value::Bool(engine.describe(id, key)?.is_some()))
}

fn has_own_property(engine: &mut Engine, call: Call) -> Fallible {
    let key = engine.to_key(call.get(engine, 0))?;
    let id = engine.to_object(call.this)?;
    Ok(Value::Bool(engine.describe(id, key)?.is_some()))
}

fn is_enumerable(engine: &mut Engine, call: Call) -> Fallible {
    let key = engine.to_key(call.get(engine, 0))?;
    let id = engine.to_object(call.this)?;
    let property = engine.describe(id, key)?;
    Ok(Value::Bool(
        property.is_some_and(|property| property.flags & ENUMERABLE != 0),
    ))
}

fn is_prototype_of(engine: &mut Engine, call: Call) -> Fallible {
    let Value::Object(id) = call.get(engine, 0) else {
        return Ok(Value::Bool(false));
    };
    let mut next = engine.prototype_of(id)?;
    while let Some(id) = next {
        if Some(id) == call.this.object() {
            return Ok(Value::Bool(true));
        }
        next = engine.prototype_of(id)?;
    }
    Ok(Value::Bool(false))
}

fn is_identical(engine: &mut Engine, call: Call) -> Fallible {
    let (one, two) = (call.get(engine, 0), call.get(engine, 1));
    Ok(Value::Bool(engine.is_identical(one, two, true)))
}

fn local_text(engine: &mut Engine, call: Call) -> Fallible {
    let method = engine.get_name(call.this, words::TO_STRING)?;
    engine.call(method, call.this, &[])
}

fn object_text(engine: &mut Engine, call: Call) -> Fallible {
    let name = match call.this {
        Value::Undefined | Value::Hole => "Undefined",
        Value::Null => "Null",
        _ => {
            let id = engine.to_object(call.this)?;
            let tag = engine.get(Value::Object(id), Key::Symbol(symbols::TO_STRING_TAG))?;
            if let Value::Text(_) = tag {
                let tag = engine.string(tag);
                return Ok(engine.text(&format!("[object {tag}]")));
            }
            match &engine.object(id).kind {
                Kind::List(_) => "Array",
                Kind::Given(_) => "Arguments",
                Kind::Function(_) | Kind::Native(..) | Kind::Bound(_) => "Function",
                Kind::Error => "Error",
                Kind::Date(_) => "Date",
                Kind::Pattern(_) => "RegExp",
                Kind::Wrapped(Value::Bool(_)) => "Boolean",
                Kind::Wrapped(Value::Text(_)) => "String",
                Kind::Wrapped(Value::Int(_) | Value::Number(_)) => "Number",
                Kind::Proxy(target, _) if engine.is_function(*target) => "Function",
                Kind::Proxy(target, _) if matches!(engine.kind(*target), Kind::List(_)) => "Array",
                _ => "Object",
            }
        }
    };
    let text: String = format!("[object {name}]");
    Ok(engine.text(&text))
}

fn own_value(engine: &mut Engine, call: Call) -> Fallible {
    engine.to_object(call.this).map(Value::Object)
}

fn reflect_define(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let key = engine.second_key(call)?;
    let wanted = engine.read_wanted(call.get(engine, 2))?;
    engine.define_wanted(id, key, &wanted).map(Value::Bool)
}

fn reflect_delete(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let key = engine.second_key(call)?;
    engine.delete(id, key).map(Value::Bool)
}

fn reflect_get(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let key = engine.second_key(call)?;
    let receiver = if call.count > 2 {
        call.get(engine, 2)
    } else {
        Value::Object(id)
    };
    engine.get_as(id, key, receiver)
}

fn reflect_set(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let key = engine.second_key(call)?;
    let value = call.get(engine, 2);
    let receiver = if call.count > 3 {
        call.get(engine, 3)
    } else {
        Value::Object(id)
    };
    engine.set_as(id, key, value, receiver).map(Value::Bool)
}

fn reflect_has(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let key = engine.second_key(call)?;
    engine.has(id, key).map(Value::Bool)
}

fn reflect_keys(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let keys = engine.own_keys(id)?;
    let keys = keys.into_iter().map(|key| engine.key_value(key)).collect();
    Ok(engine.list(keys))
}

fn reflect_close(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    engine.object_mut(id).is_closed = true;
    Ok(Value::Bool(true))
}

fn reflect_set_prototype(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.target(call)?;
    let prototype = call.get(engine, 1);
    engine.change_prototype(id, prototype).map(Value::Bool)
}

fn reflect_apply(engine: &mut Engine, call: Call) -> Fallible {
    let given = engine.list_of(call.get(engine, 2))?;
    engine.call(call.get(engine, 0), call.get(engine, 1), &given)
}
