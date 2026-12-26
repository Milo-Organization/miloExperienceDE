//! Goes over lists, texts and everything else with an iterator.

use super::objects::{Cursor, Kind, What};
use super::values::{Fallible, Id, Key, Value, symbols};
use super::{Basic, Engine};
use crate::script::names::words;
use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::vec::Vec;

impl Engine {
    /// Gets ready to go over something. The state is two values: what gives the
    /// next things, and either a place in the list, nothing for the engine's own
    /// iterators, or the function to ask.
    pub fn each(&mut self, over: Value) -> Fallible<(Value, Value)> {
        let key = Key::Symbol(symbols::ITERATOR);
        let method = match self.find(over, key)? {
            super::properties::Found::Value(method) => method,
            _ => self.get(over, key)?,
        };
        if let Value::Object(id) = over
            && let Kind::List(_) = self.object(id).kind
            && self.is_helper(method, "values")
        {
            return Ok((over, Value::Int(0)));
        }
        if !self.is_function(method) {
            let text = self.describe_short(over);
            return self.type_error(&alloc::format!("{text} is not iterable"));
        }
        let iterator = self.call(method, over, &[])?;
        self.iterator_state(iterator)
    }

    fn iterator_state(&mut self, iterator: Value) -> Fallible<(Value, Value)> {
        if !matches!(iterator, Value::Object(_)) {
            return self.type_error("Result of the Symbol.iterator method is not an object");
        }
        let next = self.get_name(iterator, words::NEXT)?;
        if matches!(self.kind(iterator), Kind::Cursor(_)) && self.is_helper(next, "next") {
            return Ok((iterator, Value::Null));
        }
        Ok((iterator, next))
    }

    pub fn is_helper(&self, function: Value, name: &str) -> bool {
        let known = self.helpers.get(name).and_then(|known| known.object());
        known.is_some() && known == function.object()
    }

    pub fn helper(&self, name: &str) -> Value {
        self.helpers.get(name).copied().unwrap_or(Value::Undefined)
    }

    /// How something looks in a message.
    pub fn describe_short(&mut self, value: Value) -> alloc::string::String {
        match value {
            Value::Object(_) if self.is_function(value) => "function".into(),
            Value::Object(_) => "object".into(),
            Value::Symbol(_) => "symbol".into(),
            Value::Text(_) => alloc::format!("\"{}\"", self.string(value)),
            _ => self.to_string(value).unwrap_or_default(),
        }
    }

    /// The same for "for await".
    pub fn each_await(&mut self, over: Value) -> Fallible<(Value, Value)> {
        let method = self.method(over, Key::Symbol(symbols::ASYNC_ITERATOR))?;
        let iterator = match method {
            Some(method) => self.call(method, over, &[])?,
            None => {
                let method = self.get(over, Key::Symbol(symbols::ITERATOR))?;
                let iterator = self.call(method, over, &[])?;
                let helper = self.helper("asyncFrom");
                self.call(helper, Value::Undefined, &[iterator])?
            }
        };
        let next = self.get_name(iterator, words::NEXT)?;
        Ok((iterator, next))
    }

    /// Everything that something goes over.
    pub fn items_of(&mut self, over: Value) -> Fallible<Vec<Value>> {
        let (from, mut state) = self.each(over)?;
        let mut items = Vec::new();
        while let Some(item) = self.next_item(from, &mut state)? {
            items.push(item);
        }
        Ok(items)
    }

    /// The next thing without calling a function of a script. Returns nothing if it
    /// needs that.
    pub fn next_quick(&mut self, from: Value, state: &mut Value) -> Option<Option<Value>> {
        let Value::Object(id) = from else {
            return None;
        };
        match *state {
            Value::Int(at) => {
                let items = self.object(id).items();
                let item = items.and_then(|items| items.get(at as usize));
                let item = item.map(|item| item.filled());
                *state = Value::Int(at + 1);
                Some(item)
            }
            Value::Null => Some(self.cursor_next(id)),
            Value::Undefined => Some(None),
            _ => None,
        }
    }

    pub fn next_item(&mut self, from: Value, state: &mut Value) -> Fallible<Option<Value>> {
        if let Some(item) = self.next_quick(from, state) {
            if item.is_none() {
                *state = Value::Undefined;
            }
            return Ok(item);
        }
        let answer = self.call(*state, from, &[])?;
        let item = self.open_answer(answer)?;
        if item.is_none() {
            *state = Value::Undefined;
        }
        Ok(item)
    }

    /// The value in `{value, done}`.
    pub fn open_answer(&mut self, answer: Value) -> Fallible<Option<Value>> {
        let Value::Object(_) = answer else {
            let text = self.describe_short(answer);
            return self.type_error(&alloc::format!("Iterator result {text} is not an object"));
        };
        let is_done = self.get_name(answer, words::DONE)?;
        if self.is_true(is_done) {
            return Ok(None);
        }
        self.get_name(answer, words::VALUE).map(Some)
    }

    /// Tells an iterator that nothing more is wanted.
    pub fn end_each(&mut self, from: Value, state: Value) -> Fallible<Option<Value>> {
        if !matches!(state, Value::Object(_)) {
            return Ok(None);
        }
        let method = self.method(from, Key::Name(words::RETURN))?;
        match method {
            Some(method) => self.call(method, from, &[]).map(Some),
            None => Ok(None),
        }
    }

    pub fn new_cursor(&mut self, over: Value, what: What) -> Value {
        let cursor = Cursor { over, at: 0, what };
        let prototype = self.basic(Basic::Cursor);
        Value::Object(self.new_object(Kind::Cursor(Box::new(cursor)), prototype))
    }

    pub fn cursor_next(&mut self, id: Id) -> Option<Value> {
        let Kind::Cursor(cursor) = &mut self.object_mut(id).kind else {
            return None;
        };
        let (over, at, what) = (cursor.over, cursor.at, cursor.what);
        cursor.at += 1;
        let pair = match over {
            Value::Text(text) => {
                let letters = self.letters(text);
                let first = *letters.get(at)?;
                let second = letters.get(at + 1).copied().unwrap_or(0);
                let is_pair = first & 0xFC00 == 0xD800 && second & 0xFC00 == 0xDC00;
                if is_pair {
                    if let Kind::Cursor(cursor) = &mut self.object_mut(id).kind {
                        cursor.at += 1;
                    }
                    return Some(self.units(Vec::from([first, second])));
                }
                return Some(self.units(Vec::from([first])));
            }
            Value::Object(over_id) => match &self.object(over_id).kind {
                Kind::Map(entries) | Kind::Set(entries) => {
                    let found = entries.next_from(at);
                    if let Some((next, key, value)) = found {
                        if let Kind::Cursor(cursor) = &mut self.object_mut(id).kind {
                            cursor.at = next;
                        }
                        Some((key, value))
                    } else {
                        None
                    }
                }
                _ => {
                    let length = match &self.object(over_id).kind {
                        Kind::List(items) | Kind::Given(items) => items.len(),
                        Kind::View(view) => view.length,
                        _ => {
                            let length = self.get_name(over, words::LENGTH).ok()?;
                            self.to_whole(length).ok()? as usize
                        }
                    };
                    if at < length {
                        let value = self.get(over, Key::Index(at as u32)).ok()?;
                        Some((Value::Int(at as i32), value))
                    } else {
                        None
                    }
                }
            },
            _ => None,
        };
        let Some((key, value)) = pair else {
            // It stays at the end, also if there is more later.
            if let Kind::Cursor(cursor) = &mut self.object_mut(id).kind {
                cursor.over = Value::Undefined;
            }
            return None;
        };
        Some(match what {
            What::Keys => key,
            What::Values | What::Text => value,
            What::Both => self.list(Vec::from([key, value])),
        })
    }

    /// The names that "for (name in object)" finds.
    pub fn names_in(&mut self, value: Value) -> Fallible<Vec<Value>> {
        if value.is_nullish() {
            return Ok(Vec::new());
        }
        let mut next = Some(self.to_object(value)?);
        let mut names = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(id) = next {
            let keys = self.own_names(id)?;
            next = self.prototype_of(id)?;
            // Names that loops do not find hide others with the same name.
            let is_last = next.is_none() && seen.is_empty();
            for key in keys {
                if is_last || seen.insert(key) {
                    names.push(self.key_value(key));
                }
            }
            if next.is_some() && self.object(id).table.len() < 200 {
                let all = self.own_keys(id)?;
                seen.extend(all);
            }
        }
        Ok(names)
    }
}
