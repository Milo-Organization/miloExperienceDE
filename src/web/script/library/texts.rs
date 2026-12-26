//! "String".

use crate::script::names::words;
use crate::script::run::convert::trim;
use crate::script::run::objects::{Call, Kind, What};
use crate::script::run::values::{Fallible, Key, TextId, Value, symbols};
use crate::script::run::{Basic, Engine};
use alloc::sync::Arc;
use alloc::vec::Vec;

type Letters = Arc<[u16]>;

impl Engine {
    pub(super) fn install_texts(&mut self) {
        let prototype = self.basic(Basic::String);
        let empty = self.text("");
        self.object_mut(prototype).kind = Kind::Wrapped(empty);
        let class = self.class("String", 1, new_text, Basic::String);
        self.methods(
            class,
            &[
                ("fromCharCode", 1, from_units),
                ("fromCodePoint", 1, from_points),
            ],
        );
        self.methods(
            prototype,
            &[
                ("at", 1, at),
                ("charAt", 1, char_at),
                ("charCodeAt", 1, unit_at),
                ("codePointAt", 1, point_at),
                ("concat", 1, concat),
                ("endsWith", 1, ends_with),
                ("includes", 1, includes),
                ("indexOf", 1, index_of),
                ("lastIndexOf", 1, last_index_of),
                ("localeCompare", 1, compare),
                ("normalize", 0, own_text),
                ("padEnd", 2, pad_end),
                ("padStart", 2, pad_start),
                ("repeat", 1, repeat),
                ("slice", 2, slice),
                ("startsWith", 1, starts_with),
                ("substr", 2, substr),
                ("substring", 2, substring),
                ("toLocaleLowerCase", 0, to_lower),
                ("toLocaleUpperCase", 0, to_upper),
                ("toLowerCase", 0, to_lower),
                ("toString", 0, own_text),
                ("toUpperCase", 0, to_upper),
                ("trim", 0, trim_both),
                ("trimEnd", 0, trim_end),
                ("trimStart", 0, trim_start),
                ("valueOf", 0, own_text),
            ],
        );
        let iterate = self.function("[Symbol.iterator]", 0, iterate);
        let flags = crate::script::run::objects::HIDDEN;
        self.define(prototype, Key::Symbol(symbols::ITERATOR), iterate, flags);
    }

    /// The text that a method is used on.
    pub fn this_text(&mut self, call: Call) -> Fallible<TextId> {
        match call.this {
            Value::Text(text) => Ok(text),
            Value::Undefined | Value::Null => {
                self.type_error("String method called on null or undefined")
            }
            this => self.to_text(this),
        }
    }

    /// Its letters, and those of the first thing given.
    fn two(&mut self, call: Call) -> Fallible<(Letters, Letters)> {
        let this = self.this_text(call)?;
        let other = call.get(self, 0);
        if let Kind::Pattern(_) = self.kind(other) {
            return self.type_error("First argument must not be a regular expression");
        }
        let other = self.to_text(other)?;
        Ok((self.letters(this), self.letters(other)))
    }

    /// A part of a text. All of it stays the same text.
    pub fn part(&mut self, text: TextId, start: usize, end: usize) -> Value {
        if start == 0 && end >= self.length_of(text) {
            return Value::Text(text);
        }
        let letters = self.letters(text);
        let part = letters.get(start..end.max(start)).unwrap_or(&[]);
        self.units(part.to_vec())
    }
}

/// The first place of a text in another one.
pub fn find(text: &[u16], wanted: &[u16], from: usize) -> Option<usize> {
    let Some((&first, rest)) = wanted.split_first() else {
        return (from <= text.len()).then_some(from);
    };
    let mut at = from;
    while at + wanted.len() <= text.len() {
        let last = text.len() - rest.len();
        at += text[at..last].iter().position(|&unit| unit == first)?;
        if text[at + 1..at + 1 + rest.len()] == *rest {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Changes all letters of a text to big or small ones.
pub fn change_case(units: &[u16], is_upper: bool) -> Vec<u16> {
    if units.iter().all(|&unit| unit < 128) {
        let change = |&unit: &u16| {
            let byte = unit as u8;
            u16::from(if is_upper {
                byte.to_ascii_uppercase()
            } else {
                byte.to_ascii_lowercase()
            })
        };
        return units.iter().map(change).collect();
    }
    let mut new = Vec::with_capacity(units.len());
    for c in char::decode_utf16(units.iter().copied()) {
        let mut both = [0; 2];
        match c {
            Ok(c) if is_upper => {
                c.to_uppercase()
                    .for_each(|c| new.extend_from_slice(c.encode_utf16(&mut both)));
            }
            Ok(c) => {
                c.to_lowercase()
                    .for_each(|c| new.extend_from_slice(c.encode_utf16(&mut both)));
            }
            Err(error) => new.push(error.unpaired_surrogate()),
        }
    }
    new
}

fn new_text(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let text = match value {
        _ if call.count == 0 => engine.text(""),
        Value::Symbol(symbol) if !call.is_new() => {
            let text = engine.key_string(Key::Symbol(symbol));
            engine.text(&text)
        }
        value => Value::Text(engine.to_text(value)?),
    };
    if call.is_new() {
        return engine.new_for(call.new_target, Basic::String, Kind::Wrapped(text));
    }
    Ok(text)
}

fn own_text(engine: &mut Engine, call: Call) -> Fallible {
    if let Kind::Wrapped(text @ Value::Text(_)) = engine.kind(call.this) {
        return Ok(*text);
    }
    engine.this_text(call).map(Value::Text)
}

fn from_units(engine: &mut Engine, call: Call) -> Fallible {
    let mut units = Vec::with_capacity(call.count);
    for at in 0..call.count {
        units.push(engine.to_bits(call.get(engine, at))? as u16);
    }
    Ok(engine.units(units))
}

fn from_points(engine: &mut Engine, call: Call) -> Fallible {
    let mut units = Vec::with_capacity(call.count);
    for at in 0..call.count {
        let point = engine.to_number(call.get(engine, at))?;
        let code = point as u32;
        if f64::from(code) != point || code > 0x10_FFFF {
            return engine.fail(Basic::RangeError, "Invalid code point");
        }
        push_point(&mut units, code);
    }
    Ok(engine.units(units))
}

pub fn push_point(units: &mut Vec<u16>, code: u32) {
    if code < 0x1_0000 {
        units.push(code as u16);
    } else {
        let code = code - 0x1_0000;
        units.push(0xD800 | (code >> 10) as u16);
        units.push(0xDC00 | (code & 0x3FF) as u16);
    }
}

fn at(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.this_text(call)?;
    let place = engine.to_whole(call.get(engine, 0))?;
    let length = engine.length_of(text) as f64;
    let place = if place < 0.0 { length + place } else { place };
    let letter = (place >= 0.0).then(|| engine.letter(text, place as usize));
    Ok(letter.flatten().unwrap_or(Value::Undefined))
}

/// The place that a script asks for, if there is a letter.
fn asked(engine: &mut Engine, call: Call) -> Fallible<Option<(TextId, usize)>> {
    let text = engine.this_text(call)?;
    let place = engine.to_whole(call.get(engine, 0))?;
    let is_there = place >= 0.0 && place < engine.length_of(text) as f64;
    Ok(is_there.then_some((text, place as usize)))
}

fn char_at(engine: &mut Engine, call: Call) -> Fallible {
    let place = asked(engine, call)?;
    let letter = place.and_then(|(text, at)| engine.letter(text, at));
    Ok(letter.unwrap_or_else(|| engine.name_text(words::EMPTY_TEXT)))
}

fn unit_at(engine: &mut Engine, call: Call) -> Fallible {
    Ok(match asked(engine, call)? {
        Some((text, at)) => Value::Int(i32::from(engine.letters(text)[at])),
        None => Value::Number(f64::NAN),
    })
}

fn point_at(engine: &mut Engine, call: Call) -> Fallible {
    let Some((text, at)) = asked(engine, call)? else {
        return Ok(Value::Undefined);
    };
    Ok(Value::Int(point(&engine.letters(text), at).0 as i32))
}

/// The character at a place, and how many units it has.
pub fn point(units: &[u16], at: usize) -> (u32, usize) {
    let first = u32::from(units[at]);
    if first & 0xFC00 == 0xD800
        && let Some(&second) = units.get(at + 1)
        && second & 0xFC00 == 0xDC00
    {
        let code = (first & 0x3FF) << 10 | u32::from(second) & 0x3FF;
        return (code + 0x1_0000, 2);
    }
    (first, 1)
}

fn concat(engine: &mut Engine, call: Call) -> Fallible {
    let mut all = engine.this_text(call)?;
    for at in 0..call.count {
        let next = engine.to_text(call.get(engine, at))?;
        if let Value::Text(both) = engine.join(all, next)? {
            all = both;
        }
    }
    Ok(Value::Text(all))
}

fn includes(engine: &mut Engine, call: Call) -> Fallible {
    let (text, wanted) = engine.two(call)?;
    let from = engine.to_place(call.get(engine, 1), text.len(), 0)?;
    Ok(Value::Bool(find(&text, &wanted, from).is_some()))
}

fn index_of(engine: &mut Engine, call: Call) -> Fallible {
    let this = engine.this_text(call)?;
    let wanted = engine.to_text(call.get(engine, 0))?;
    let (text, wanted) = (engine.letters(this), engine.letters(wanted));
    let from = engine.to_whole(call.get(engine, 1))?.max(0.0) as usize;
    let place = find(&text, &wanted, from.min(text.len()));
    Ok(place.map_or(Value::Int(-1), Value::count))
}

fn last_index_of(engine: &mut Engine, call: Call) -> Fallible {
    let (text, wanted) = engine.two(call)?;
    let from = engine.to_number(call.get(engine, 1))?;
    let Some(last) = text.len().checked_sub(wanted.len()) else {
        return Ok(Value::Int(-1));
    };
    let last = if from.is_nan() {
        last
    } else {
        last.min(from.max(0.0) as usize)
    };
    let place = (0..=last).rev().find(|&at| text[at..].starts_with(&wanted));
    Ok(place.map_or(Value::Int(-1), Value::count))
}

fn starts_with(engine: &mut Engine, call: Call) -> Fallible {
    let (text, wanted) = engine.two(call)?;
    let from = engine.to_place(call.get(engine, 1), text.len(), 0)?;
    Ok(Value::Bool(text[from..].starts_with(&wanted)))
}

fn ends_with(engine: &mut Engine, call: Call) -> Fallible {
    let (text, wanted) = engine.two(call)?;
    let end = engine.to_place(call.get(engine, 1), text.len(), text.len())?;
    Ok(Value::Bool(text[..end].ends_with(&wanted)))
}

/// Puts words in the order of a dictionary: small and big letters together.
pub fn compare_words(left: &[u16], right: &[u16]) -> i32 {
    let small = |units: &[u16]| change_case(units, false);
    let plain = |units: Vec<u16>| -> Vec<u16> { units.into_iter().map(plain_letter).collect() };
    let (one, two) = (small(left), small(right));
    let order = plain(one.clone()).cmp(&plain(two.clone()));
    // Then letters without dots and lines come first, and then small ones.
    order
        .then_with(|| one.cmp(&two))
        .then_with(|| right.cmp(left)) as i32
}

/// The letter without its dots and lines.
fn plain_letter(unit: u16) -> u16 {
    const FROM: &str = "àáâãäåçèéêëìíîïñòóôõöùúûüýÿ";
    const TO: &str = "aaaaaaceeeeiiiinooooouuuuyy";
    if unit < 128 {
        return unit;
    }
    let mut both = FROM.chars().zip(TO.chars());
    let found = both.find(|&(from, _)| from as u32 == u32::from(unit));
    found.map_or(unit, |(_, to)| to as u16)
}

fn compare(engine: &mut Engine, call: Call) -> Fallible {
    let (text, other) = engine.two(call)?;
    Ok(Value::Int(compare_words(&text, &other)))
}

fn pad(engine: &mut Engine, call: Call, at_start: bool) -> Fallible {
    let this = engine.this_text(call)?;
    let text = engine.letters(this);
    let length = engine.to_whole(call.get(engine, 0))?.max(0.0) as usize;
    let with = match call.get(engine, 1) {
        Value::Undefined => Vec::from([u16::from(b' ')]),
        with => {
            let with = engine.to_text(with)?;
            engine.letters(with).to_vec()
        }
    };
    if length <= text.len() || with.is_empty() || length > 1 << 26 {
        return Ok(Value::Text(this));
    }
    let more = with.iter().copied().cycle().take(length - text.len());
    let units = if at_start {
        more.chain(text.iter().copied()).collect()
    } else {
        text.iter().copied().chain(more).collect()
    };
    Ok(engine.units(units))
}

fn pad_start(engine: &mut Engine, call: Call) -> Fallible {
    pad(engine, call, true)
}

fn pad_end(engine: &mut Engine, call: Call) -> Fallible {
    pad(engine, call, false)
}

fn repeat(engine: &mut Engine, call: Call) -> Fallible {
    let this = engine.this_text(call)?;
    let text = engine.letters(this);
    let count = engine.to_whole(call.get(engine, 0))?;
    if count < 0.0 || count * text.len() as f64 > (1 << 27) as f64 {
        return engine.fail(Basic::RangeError, "Invalid count value");
    }
    let units = text.repeat(count as usize);
    Ok(engine.units(units))
}

fn slice(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.this_text(call)?;
    let length = engine.length_of(text);
    let start = engine.to_place(call.get(engine, 0), length, 0)?;
    let end = engine.to_place(call.get(engine, 1), length, length)?;
    Ok(engine.part(text, start, end))
}

fn substring(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.this_text(call)?;
    let length = engine.length_of(text);
    let place = |engine: &mut Engine, at, otherwise| -> Fallible<usize> {
        Ok(match call.get(engine, at) {
            Value::Undefined => otherwise,
            place => (engine.to_whole(place)?.max(0.0) as usize).min(length),
        })
    };
    let (start, end) = (place(engine, 0, 0)?, place(engine, 1, length)?);
    Ok(engine.part(text, start.min(end), start.max(end)))
}

fn substr(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.this_text(call)?;
    let length = engine.length_of(text);
    let start = engine.to_place(call.get(engine, 0), length, 0)?;
    let count = match call.get(engine, 1) {
        Value::Undefined => length,
        count => engine.to_whole(count)?.max(0.0) as usize,
    };
    Ok(engine.part(text, start, start.saturating_add(count).min(length)))
}

fn cased(engine: &mut Engine, call: Call, is_upper: bool) -> Fallible {
    let text = engine.this_text(call)?;
    let units = change_case(&engine.letters(text), is_upper);
    Ok(engine.units(units))
}

fn to_lower(engine: &mut Engine, call: Call) -> Fallible {
    cased(engine, call, false)
}

fn to_upper(engine: &mut Engine, call: Call) -> Fallible {
    cased(engine, call, true)
}

fn trimmed(engine: &mut Engine, call: Call, at_start: bool, at_end: bool) -> Fallible {
    let text = engine.this_text(call)?;
    let letters = engine.letters(text);
    let part = trim(&letters, at_start, at_end);
    if part.len() == letters.len() {
        return Ok(Value::Text(text));
    }
    Ok(engine.units(part.to_vec()))
}

fn trim_both(engine: &mut Engine, call: Call) -> Fallible {
    trimmed(engine, call, true, true)
}

fn trim_start(engine: &mut Engine, call: Call) -> Fallible {
    trimmed(engine, call, true, false)
}

fn trim_end(engine: &mut Engine, call: Call) -> Fallible {
    trimmed(engine, call, false, true)
}

fn iterate(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.this_text(call)?;
    Ok(engine.new_cursor(Value::Text(text), What::Text))
}
