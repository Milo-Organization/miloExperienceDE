//! "Array".

use crate::script::names::words;
use crate::script::run::objects::{Call, Kind, What};
use crate::script::run::values::{Fallible, Key, Value, symbols};
use crate::script::run::{Basic, Engine};
use alloc::vec::Vec;
use core::cmp::Ordering;

impl Engine {
    pub(super) fn install_lists(&mut self) {
        let prototype = self.basic(Basic::Array);
        self.object_mut(prototype).kind = Kind::List(Vec::new());
        let class = self.class("Array", 1, new_list, Basic::Array);
        self.methods(class, &[("isArray", 1, is_list), ("of", 0, of)]);
        self.methods(
            prototype,
            &[
                ("at", 1, at),
                ("concat", 1, concat),
                ("entries", 0, entries),
                ("fill", 1, fill),
                ("includes", 1, includes),
                ("indexOf", 1, index_of),
                ("join", 1, join),
                ("keys", 0, keys),
                ("lastIndexOf", 1, last_index_of),
                ("pop", 0, pop),
                ("push", 1, push),
                ("reverse", 0, reverse),
                ("shift", 0, shift),
                ("slice", 2, slice),
                ("splice", 2, splice),
                ("toString", 0, list_text),
                ("unshift", 1, unshift),
                ("values", 0, values),
            ],
        );
        let key = self.str_key("values");
        let values = self.object(prototype).table.get(key).map(|p| p.value);
        let values = values.unwrap_or(Value::Undefined);
        self.helpers.insert("values", values);
        let flags = crate::script::run::objects::HIDDEN;
        self.define(prototype, Key::Symbol(symbols::ITERATOR), values, flags);
        let cursor = self.basic(Basic::Cursor);
        let next = self.function("next", 0, cursor_next);
        self.set_hidden(cursor, "next", next);
        self.helpers.insert("next", next);
        self.tag(cursor, "Array Iterator");
    }

    /// The things in a list. Gaps stay gaps.
    fn items(&mut self, value: Value) -> Fallible<Vec<Value>> {
        if let Value::Object(id) = value
            && let Some(items) = self.object(id).items()
        {
            return Ok(items.clone());
        }
        let id = self.to_object(value)?;
        self.list_of(Value::Object(id))
    }

    /// Changes a list, or something that only looks like one.
    fn change<T>(
        &mut self,
        value: Value,
        action: impl FnOnce(&mut Vec<Value>) -> T,
    ) -> Fallible<T> {
        let id = self.to_object(value)?;
        let object = self.object_mut(id);
        let is_free = !object.is_closed && !object.is_frozen;
        if let Some(items) = object.items_mut() {
            if !is_free {
                return self.type_error("Cannot change a list that is not extensible");
            }
            let before = items.len();
            let result = action(items);
            let after = items.len();
            self.heap.new += after.saturating_sub(before) * 16;
            return Ok(result);
        }
        let value = Value::Object(id);
        let mut items = self.list_of(value)?;
        let before = items.len();
        let result = action(&mut items);
        let after = items.len();
        for (at, item) in items.into_iter().enumerate() {
            self.set(value, Key::Index(at as u32), item.filled())?;
        }
        for at in after..before {
            self.delete(id, Key::Index(at as u32))?;
        }
        self.set_name(value, words::LENGTH, Value::count(after))?;
        Ok(result)
    }

    fn rest_given(&self, call: Call, from: usize) -> Vec<Value> {
        (from..call.count).map(|at| call.get(self, at)).collect()
    }

    /// Lists can be in themselves, so this counts how deep it is.
    pub fn join_items(&mut self, value: Value, between: &[u16]) -> Fallible<Vec<u16>> {
        if self.depth > 60 {
            return Ok(Vec::new());
        }
        let mut units = Vec::new();
        for (at, item) in self.items(value)?.into_iter().enumerate() {
            if at > 0 {
                units.extend_from_slice(between);
            }
            if !item.is_nullish() && !matches!(item, Value::Hole) {
                let text = self.to_text(item)?;
                units.extend_from_slice(&self.letters(text));
            }
        }
        Ok(units)
    }

    /// Puts texts in order, or anything else by how it is written.
    pub fn sort_plain(&mut self, items: &mut [Value]) -> Fallible<()> {
        let mut keyed = Vec::new();
        for &item in items.iter() {
            let is_nothing = matches!(item, Value::Undefined | Value::Hole);
            let text = if is_nothing {
                None
            } else {
                let text = self.to_text(item)?;
                Some(self.letters(text))
            };
            keyed.push((text, item));
        }
        keyed.sort_by(|a, b| match (&a.0, &b.0) {
            (Some(a), Some(b)) => a.cmp(b),
            (None, None) => Ordering::Equal,
            (None, _) => Ordering::Greater,
            (_, None) => Ordering::Less,
        });
        for (item, (_, sorted)) in items.iter_mut().zip(keyed) {
            *item = sorted;
        }
        Ok(())
    }
}

fn new_list(engine: &mut Engine, call: Call) -> Fallible {
    let first = call.get(engine, 0);
    let items = match (call.count, first) {
        (1, Value::Int(count)) => {
            if !(0..=50_000_000).contains(&count) {
                return engine.fail(Basic::RangeError, "Invalid array length");
            }
            engine.heap.new += count as usize * 16;
            alloc::vec![Value::Hole; count as usize]
        }
        (1, Value::Number(_)) => return engine.fail(Basic::RangeError, "Invalid array length"),
        _ => engine.rest_given(call, 0),
    };
    engine.new_for(call.new_target, Basic::Array, Kind::List(items))
}

fn is_list(engine: &mut Engine, call: Call) -> Fallible {
    let mut value = call.get(engine, 0);
    while let Kind::Proxy(target, _) = engine.kind(value) {
        value = *target;
    }
    Ok(Value::Bool(matches!(engine.kind(value), Kind::List(_))))
}

fn of(engine: &mut Engine, call: Call) -> Fallible {
    let items = engine.rest_given(call, 0);
    Ok(engine.list(items))
}

fn at(engine: &mut Engine, call: Call) -> Fallible {
    let place = engine.to_whole(call.get(engine, 0))?;
    let length = engine.get_name(call.this, words::LENGTH)?;
    let length = engine.to_whole(length)?;
    let place = if place < 0.0 { length + place } else { place };
    if place < 0.0 || place >= length {
        return Ok(Value::Undefined);
    }
    engine.get(call.this, Key::Index(place as u32))
}

fn concat(engine: &mut Engine, call: Call) -> Fallible {
    let mut all = Vec::new();
    let first = engine.to_object(call.this)?;
    let given = engine.rest_given(call, 0);
    for value in core::iter::once(Value::Object(first)).chain(given) {
        match engine.kind(value) {
            Kind::List(items) => all.extend_from_slice(items),
            Kind::Proxy(target, _) if matches!(engine.kind(*target), Kind::List(_)) => {
                let items = engine.list_of(value)?;
                all.extend(items);
            }
            _ => all.push(value),
        }
    }
    Ok(engine.list(all))
}

fn new_cursor(engine: &mut Engine, call: Call, what: What) -> Fallible {
    let over = engine.to_object(call.this)?;
    Ok(engine.new_cursor(Value::Object(over), what))
}

fn entries(engine: &mut Engine, call: Call) -> Fallible {
    new_cursor(engine, call, What::Both)
}

fn keys(engine: &mut Engine, call: Call) -> Fallible {
    new_cursor(engine, call, What::Keys)
}

fn values(engine: &mut Engine, call: Call) -> Fallible {
    new_cursor(engine, call, What::Values)
}

fn cursor_next(engine: &mut Engine, call: Call) -> Fallible {
    let Value::Object(id) = call.this else {
        return engine.type_error("next method called on incompatible receiver");
    };
    let item = engine.cursor_next(id);
    Ok(engine.answer(item.unwrap_or(Value::Undefined), item.is_none()))
}

fn fill(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let length = engine.items(call.this)?.len();
    let start = engine.to_place(call.get(engine, 1), length, 0)?;
    let end = engine.to_place(call.get(engine, 2), length, length)?;
    engine.change(call.this, |items| {
        let end = end.min(items.len());
        if start < end {
            items[start..end].fill(value);
        }
    })?;
    Ok(call.this)
}

/// Looks for something in a list, without copying that.
fn find(
    engine: &mut Engine,
    call: Call,
    is_last: bool,
    is_nan_fine: bool,
) -> Fallible<Option<usize>> {
    let wanted = call.get(engine, 0);
    let id = engine.to_object(call.this)?;
    let other = if engine.object(id).items().is_none() {
        engine.list_of(Value::Object(id))?
    } else {
        Vec::new()
    };
    let length = engine.object(id).items().map_or(other.len(), Vec::len);
    let item = |engine: &Engine, at: usize| match engine.object(id).items() {
        Some(items) => items.get(at).copied().unwrap_or(Value::Hole),
        None => other[at],
    };
    let fits = |engine: &mut Engine, at: usize| {
        let item = item(engine, at);
        if is_nan_fine {
            engine.is_identical(item.filled(), wanted, false)
        } else {
            !matches!(item, Value::Hole) && engine.is_same(item, wanted)
        }
    };
    if is_last {
        let start = if call.count > 1 {
            let start = engine.to_whole(call.get(engine, 1))?;
            if start < 0.0 {
                (length as f64 + start + 1.0).max(0.0) as usize
            } else {
                (start as usize + 1).min(length)
            }
        } else {
            length
        };
        return Ok((0..start).rev().find(|&at| fits(engine, at)));
    }
    let start = engine.to_place(call.get(engine, 1), length, 0)?;
    Ok((start..length).find(|&at| fits(engine, at)))
}

fn place_or_nothing(place: Option<usize>) -> Value {
    place.map_or(Value::Int(-1), Value::count)
}

fn includes(engine: &mut Engine, call: Call) -> Fallible {
    Ok(Value::Bool(find(engine, call, false, true)?.is_some()))
}

fn index_of(engine: &mut Engine, call: Call) -> Fallible {
    find(engine, call, false, false).map(place_or_nothing)
}

fn last_index_of(engine: &mut Engine, call: Call) -> Fallible {
    find(engine, call, true, false).map(place_or_nothing)
}

fn join(engine: &mut Engine, call: Call) -> Fallible {
    let between = match call.get(engine, 0) {
        Value::Undefined => Vec::from([u16::from(b',')]),
        between => {
            let text = engine.to_text(between)?;
            engine.letters(text).to_vec()
        }
    };
    let units = engine.join_items(call.this, &between)?;
    Ok(engine.units(units))
}

fn list_text(engine: &mut Engine, call: Call) -> Fallible {
    let units = engine.join_items(call.this, &[u16::from(b',')])?;
    Ok(engine.units(units))
}

fn pop(engine: &mut Engine, call: Call) -> Fallible {
    let last = engine.change(call.this, Vec::pop)?;
    Ok(last.unwrap_or(Value::Undefined).filled())
}

fn push(engine: &mut Engine, call: Call) -> Fallible {
    if let (1, Value::Object(id)) = (call.count, call.this) {
        // The most usual case.
        let value = call.get(engine, 0);
        let object = engine.object_mut(id);
        if let (Kind::List(items), false) = (&mut object.kind, object.is_closed) {
            items.push(value);
            let length = items.len();
            engine.heap.new += 16;
            return Ok(Value::count(length));
        }
    }
    let given = engine.rest_given(call, 0);
    let id = engine.to_object(call.this)?;
    if engine.object(id).items().is_none() {
        // Something else with a length. What it has already does not matter.
        let this = Value::Object(id);
        let length = engine.get_name(this, words::LENGTH)?;
        let mut length = engine.to_whole(length)?.max(0.0) as usize;
        for value in given {
            let key = engine.to_key(Value::count(length))?;
            engine.set(this, key, value)?;
            length += 1;
        }
        engine.set_name(this, words::LENGTH, Value::count(length))?;
        return Ok(Value::count(length));
    }
    engine.change(call.this, |items| {
        items.extend(given);
        Value::count(items.len())
    })
}

fn reverse(engine: &mut Engine, call: Call) -> Fallible {
    engine.change(call.this, |items| items.reverse())?;
    Ok(call.this)
}

fn shift(engine: &mut Engine, call: Call) -> Fallible {
    engine.change(call.this, |items| {
        if items.is_empty() {
            Value::Undefined
        } else {
            items.remove(0).filled()
        }
    })
}

fn slice(engine: &mut Engine, call: Call) -> Fallible {
    let items = engine.items(call.this)?;
    let start = engine.to_place(call.get(engine, 0), items.len(), 0)?;
    let end = engine.to_place(call.get(engine, 1), items.len(), items.len())?;
    let part = items.get(start..end).unwrap_or(&[]).to_vec();
    Ok(engine.list(part))
}

fn splice(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_object(call.this)?;
    let length = match engine.object(id).items() {
        Some(items) => items.len(),
        None => engine.list_of(Value::Object(id))?.len(),
    };
    let start = engine.to_place(call.get(engine, 0), length, 0)?;
    let count = match call.count {
        0 => 0,
        1 => length - start,
        _ => {
            let count = engine.to_whole(call.get(engine, 1))?;
            (count.max(0.0) as usize).min(length - start)
        }
    };
    let new = engine.rest_given(call, 2);
    let gone = engine.change(Value::Object(id), |items| {
        items.splice(start..start + count, new).collect::<Vec<_>>()
    })?;
    Ok(engine.list(gone))
}

fn unshift(engine: &mut Engine, call: Call) -> Fallible {
    let given = engine.rest_given(call, 0);
    engine.change(call.this, |items| {
        items.splice(0..0, given);
        Value::count(items.len())
    })
}
