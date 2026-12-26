//! Turns values into other kinds of values.

use super::heap::Letters;
use super::objects::Kind;
use super::values::{Fallible, Id, Key, TextId, Value, symbols, whole};
use super::{Basic, Engine};
use crate::script::names::words;
use crate::script::read::tokens::is_space;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What an object should rather become.
#[derive(Clone, Copy, PartialEq)]
pub enum Wish {
    None,
    Number,
    Text,
}

/// The longest text there can be.
const LONGEST: usize = 1 << 28;

impl Engine {
    pub fn is_true(&self, value: Value) -> bool {
        match value {
            Value::Undefined | Value::Null | Value::Hole => false,
            Value::Bool(value) => value,
            Value::Int(number) => number != 0,
            Value::Number(number) => number.to_bits() << 1 != 0 && !number.is_nan(),
            Value::Text(text) => self.length_of(text) > 0,
            Value::Symbol(_) | Value::Object(_) => true,
        }
    }

    pub fn to_primitive(&mut self, value: Value, wish: Wish) -> Fallible {
        let Value::Object(id) = value else {
            return Ok(value);
        };
        if let Some(method) = self.method(value, Key::Symbol(symbols::TO_PRIMITIVE))? {
            let wish = match wish {
                Wish::None => words::DEFAULT,
                Wish::Number => words::NUMBER,
                Wish::Text => words::STRING,
            };
            let wish = self.name_text(wish);
            let result = self.call(method, value, &[wish])?;
            if !matches!(result, Value::Object(_)) {
                return Ok(result);
            }
            return self.type_error("Cannot convert object to primitive value");
        }
        let is_date = matches!(self.object(id).kind, Kind::Date(_));
        let mut names = [words::VALUE_OF, words::TO_STRING];
        if wish == Wish::Text || (wish == Wish::None && is_date) {
            names.reverse();
        }
        for name in names {
            let method = self.get_name(value, name)?;
            if self.is_function(method) {
                let result = self.call(method, value, &[])?;
                if !matches!(result, Value::Object(_)) {
                    return Ok(result);
                }
            }
        }
        self.type_error("Cannot convert object to primitive value")
    }

    pub fn to_number(&mut self, value: Value) -> Fallible<f64> {
        Ok(match value {
            Value::Int(number) => f64::from(number),
            Value::Number(number) => number,
            Value::Undefined | Value::Hole => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(value) => f64::from(u8::from(value)),
            Value::Text(text) => number_of(&self.letters(text)),
            Value::Symbol(_) => {
                return self.type_error("Cannot convert a Symbol value to a number");
            }
            Value::Object(_) => {
                let value = self.to_primitive(value, Wish::Number)?;
                return self.to_number(value);
            }
        })
    }

    /// The same, but as a value.
    pub fn to_numeric(&mut self, value: Value) -> Fallible {
        match value {
            Value::Int(_) | Value::Number(_) => Ok(value),
            _ => Ok(Value::number(self.to_number(value)?)),
        }
    }

    /// The low 32 bits.
    pub fn to_bits(&mut self, value: Value) -> Fallible<i32> {
        if let Value::Int(number) = value {
            return Ok(number);
        }
        Ok(bits_of(self.to_number(value)?))
    }

    /// A whole number, for places in lists and texts.
    pub fn to_whole(&mut self, value: Value) -> Fallible<f64> {
        if let Value::Int(number) = value {
            return Ok(f64::from(number));
        }
        let number = self.to_number(value)?;
        Ok(if number.is_nan() {
            0.0
        } else {
            crate::script::library::math::trunc(number)
        })
    }

    /// A place in something with a length. Negative ones count from its end.
    pub fn to_place(&mut self, value: Value, length: usize, otherwise: usize) -> Fallible<usize> {
        let place = match value {
            Value::Undefined => return Ok(otherwise),
            Value::Int(place) => i64::from(place),
            _ => self.to_whole(value)? as i64,
        };
        let length = length as i64;
        Ok(if place < 0 {
            (length + place).max(0)
        } else {
            place.min(length)
        } as usize)
    }

    pub fn to_text(&mut self, value: Value) -> Fallible<TextId> {
        let text = match value {
            Value::Text(text) => return Ok(text),
            Value::Int(number) => {
                let text = number.to_string();
                self.text(&text)
            }
            Value::Number(number) => {
                let text = number_text(number);
                self.text(&text)
            }
            Value::Undefined | Value::Hole => self.name_text(words::UNDEFINED),
            Value::Null => self.name_text(words::NULL),
            Value::Bool(true) => self.name_text(words::TRUE),
            Value::Bool(false) => self.name_text(words::FALSE),
            Value::Symbol(_) => {
                return self.type_error("Cannot convert a Symbol value to a string");
            }
            Value::Object(_) => {
                let value = self.to_primitive(value, Wish::Text)?;
                return self.to_text(value);
            }
        };
        match text {
            Value::Text(text) => Ok(text),
            _ => self.type_error("this is no text"),
        }
    }

    /// The text as the rest of the browser uses it.
    pub fn to_string(&mut self, value: Value) -> Fallible<String> {
        let text = self.to_text(value)?;
        Ok(String::from_utf16_lossy(&self.letters(text)))
    }

    pub fn to_key(&mut self, value: Value) -> Fallible<Key> {
        match value {
            Value::Int(number) if number >= 0 => Ok(Key::Index(number as u32)),
            Value::Symbol(symbol) => Ok(Key::Symbol(symbol)),
            Value::Text(text) => Ok(self.text_key(text)),
            Value::Object(_) => {
                let value = self.to_primitive(value, Wish::Text)?;
                self.to_key(value)
            }
            _ => {
                let text = self.to_text(value)?;
                Ok(self.text_key(text))
            }
        }
    }

    fn text_key(&mut self, text: TextId) -> Key {
        let known = self.heap.texts.get(text.0).name.get();
        if known != 0 {
            return self.name_key(known - 1);
        }
        let units = self.letters(text);
        let name = self.names.add(&units);
        self.heap.texts.get(text.0).name.set(name + 1);
        self.name_key(name)
    }

    /// Names such as "12" are places in lists.
    pub fn name_key(&self, name: u32) -> Key {
        match index_of(self.names.text(name)) {
            Some(index) => Key::Index(index),
            None => Key::Name(name),
        }
    }

    pub fn str_key(&mut self, name: &str) -> Key {
        let name = self.names.add_str(name);
        self.name_key(name)
    }

    /// The text or symbol for a key.
    pub fn key_value(&mut self, key: Key) -> Value {
        match key {
            Key::Name(name) => self.name_text(name),
            Key::Index(index) => {
                let text = index.to_string();
                self.text(&text)
            }
            Key::Symbol(symbol) => Value::Symbol(symbol),
            Key::Gone => Value::Undefined,
        }
    }

    /// How a key looks in messages.
    pub fn key_string(&mut self, key: Key) -> String {
        match key {
            Key::Name(name) => {
                let text = String::from_utf16_lossy(self.names.text(name));
                let text = text.trim_start_matches('\0');
                text.split(':').next().unwrap_or(text).into()
            }
            Key::Index(index) => index.to_string(),
            Key::Symbol(symbol) => {
                let text = self.symbols[symbol.0 as usize];
                format!("Symbol({})", self.string(text))
            }
            Key::Gone => String::new(),
        }
    }

    /// Something with properties for any value.
    pub fn to_object(&mut self, value: Value) -> Fallible<Id> {
        let basic = match value {
            Value::Object(id) => return Ok(id),
            Value::Undefined | Value::Null | Value::Hole => {
                return self.type_error("Cannot convert undefined or null to object");
            }
            Value::Bool(_) => Basic::Boolean,
            Value::Int(_) | Value::Number(_) => Basic::Number,
            Value::Text(_) => Basic::String,
            Value::Symbol(_) => Basic::Symbol,
        };
        Ok(self.new_object(Kind::Wrapped(value), self.basic(basic)))
    }

    /// Puts two texts together. Long ones only get copied when something reads them.
    pub fn join(&mut self, left: TextId, right: TextId) -> Fallible {
        let (a, b) = (self.length_of(left), self.length_of(right));
        if a == 0 {
            return Ok(Value::Text(right));
        }
        if b == 0 {
            return Ok(Value::Text(left));
        }
        if a + b > LONGEST {
            return self.fail(Basic::RangeError, "Invalid string length");
        }
        if a + b < 24 {
            let mut units = Vec::with_capacity(a + b);
            units.extend_from_slice(&self.letters(left));
            units.extend_from_slice(&self.letters(right));
            return Ok(self.units(units));
        }
        let letters = Letters::Joined(left, right);
        Ok(Value::Text(self.heap.add_text(letters, (a + b) as u32, 0)))
    }

    /// Are two texts the same?
    pub fn is_same_text(&mut self, left: TextId, right: TextId) -> bool {
        if left == right {
            return true;
        }
        let (a, b) = (self.heap.texts.get(left.0), self.heap.texts.get(right.0));
        if a.length != b.length {
            return false;
        }
        let (a, b) = (a.name.get(), b.name.get());
        if a != 0 && b != 0 {
            return a == b;
        }
        self.letters(left) == self.letters(right)
    }

    /// `===`
    pub fn is_same(&mut self, left: Value, right: Value) -> bool {
        match (left, right) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Text(a), Value::Text(b)) => self.is_same_text(a, b),
            (Value::Object(a), Value::Object(b)) => a == b,
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Symbol(a), Value::Symbol(b)) => a == b,
            (Value::Number(a), Value::Number(b)) => a == b,
            // Only -0 is the same as a whole number.
            (Value::Number(a), Value::Int(0)) | (Value::Int(0), Value::Number(a)) => a == 0.0,
            _ => false,
        }
    }

    /// Like `===`, but NaN is itself. If zeros count, -0 is not 0.
    pub fn is_identical(&mut self, left: Value, right: Value, do_zeros_count: bool) -> bool {
        match (left, right) {
            (Value::Number(a), Value::Number(b)) => {
                a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
            }
            (Value::Number(_), Value::Int(_)) | (Value::Int(_), Value::Number(_))
                if do_zeros_count =>
            {
                false
            }
            _ => self.is_same(left, right),
        }
    }

    /// `==`
    pub fn is_equal(&mut self, left: Value, right: Value) -> Fallible<bool> {
        use Value::{Bool, Int, Number, Object, Text};
        Ok(match (left, right) {
            (a, b) if a.is_nullish() || b.is_nullish() => a.is_nullish() && b.is_nullish(),
            (Object(_), Object(_)) | (Text(_), Text(_)) | (Bool(_), Bool(_)) => {
                self.is_same(left, right)
            }
            (Int(_) | Number(_), Int(_) | Number(_)) => self.is_same(left, right),
            (Int(_) | Number(_), Text(_))
            | (Text(_), Int(_) | Number(_))
            | (Bool(_), _)
            | (_, Bool(_)) => {
                let is_object = |value| matches!(value, Object(_) | Value::Symbol(_));
                if is_object(left) || is_object(right) {
                    let (left, right) = if is_object(left) {
                        (left, right)
                    } else {
                        (right, left)
                    };
                    let right = self.to_numeric(right)?;
                    return self.is_equal(left, right);
                }
                let (left, right) = (self.to_numeric(left)?, self.to_numeric(right)?);
                self.is_same(left, right)
            }
            (Object(_), _) => {
                let left = self.to_primitive(left, Wish::None)?;
                return self.is_equal(left, right);
            }
            (_, Object(_)) => {
                let right = self.to_primitive(right, Wish::None)?;
                return self.is_equal(left, right);
            }
            _ => self.is_same(left, right),
        })
    }

    pub fn type_name(&self, value: Value) -> u32 {
        match value {
            Value::Undefined | Value::Hole => words::UNDEFINED,
            Value::Null => words::OBJECT,
            Value::Bool(_) => words::BOOLEAN,
            Value::Int(_) | Value::Number(_) => words::NUMBER,
            Value::Text(_) => words::STRING,
            Value::Symbol(_) => words::SYMBOL,
            Value::Object(_) if self.is_function(value) => words::FUNCTION,
            Value::Object(_) => words::OBJECT,
        }
    }

    pub fn is_function(&self, value: Value) -> bool {
        match self.kind(value) {
            Kind::Function(_) | Kind::Native(..) | Kind::Bound(_) => true,
            Kind::Proxy(target, _) => self.is_function(*target),
            _ => false,
        }
    }
}

/// The place in a list that a text means, if it is one.
pub fn index_of(text: &[u16]) -> Option<u32> {
    if text.is_empty() || text.len() > 10 || (text[0] == 48 && text.len() > 1) {
        return None;
    }
    let mut index: u32 = 0;
    for &unit in text {
        let digit = u32::from(unit).wrapping_sub(48);
        if digit > 9 {
            return None;
        }
        index = index.checked_mul(10)?.checked_add(digit)?;
    }
    (index != u32::MAX).then_some(index)
}

/// Cuts a number down to its low 32 bits.
pub fn bits_of(number: f64) -> i32 {
    if let Some(whole) = whole(number) {
        return whole;
    }
    let bits = number.to_bits();
    let exponent = (bits >> 52 & 0x7FF) as i32 - 1075;
    let digits = bits & ((1 << 52) - 1) | 1 << 52;
    let size = match exponent {
        ..=-53 | 32.. => 0,
        ..0 => (digits >> -exponent) as u32,
        _ => (digits << exponent) as u32,
    };
    let size = size as i32;
    if bits >> 63 == 1 {
        size.wrapping_neg()
    } else {
        size
    }
}

fn is_blank(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_space)
}

/// Cuts off spaces and line ends.
pub fn trim(mut units: &[u16], at_start: bool, at_end: bool) -> &[u16] {
    while let [first, rest @ ..] = units
        && at_start
        && is_blank(*first)
    {
        units = rest;
    }
    while let [rest @ .., last] = units
        && at_end
        && is_blank(*last)
    {
        units = rest;
    }
    units
}

/// The number that a text is, or NaN.
pub fn number_of(units: &[u16]) -> f64 {
    let units = trim(units, true, true);
    if units.is_empty() {
        return 0.0;
    }
    if units.len() < 10 && units.iter().all(|unit| (48..58).contains(unit)) {
        let number = units
            .iter()
            .fold(0, |sum, &unit| sum * 10 + i32::from(unit) - 48);
        return f64::from(number);
    }
    let text = String::from_utf16_lossy(units);
    let radix = match text.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => 10,
    };
    if radix != 10 {
        let digits = &text[2..];
        let mut number = if digits.is_empty() { f64::NAN } else { 0.0 };
        for digit in digits.chars() {
            let digit = digit.to_digit(radix).map_or(f64::NAN, f64::from);
            number = number * f64::from(radix) + digit;
        }
        return number;
    }
    match text.strip_prefix(['+', '-']).unwrap_or(&text) {
        "Infinity" if text.starts_with('-') => f64::NEG_INFINITY,
        "Infinity" => f64::INFINITY,
        rest if rest.starts_with(['+', '-']) => f64::NAN,
        _ => {
            let is_good =
                |b: u8| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-');
            let number = text.bytes().all(is_good).then(|| text.parse().ok());
            number.flatten().unwrap_or(f64::NAN)
        }
    }
}

/// How a number is written.
pub fn number_text(number: f64) -> String {
    if number.is_nan() {
        return "NaN".into();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .into();
    }
    if number == 0.0 {
        return "0".into();
    }
    let text = format!("{number:e}");
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", &text[..]),
    };
    let (digits, exponent) = text.split_once('e').unwrap_or((text, "0"));
    let digits = digits.replace('.', "");
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let count = digits.len() as i32;
    let text = if count <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - count) as usize))
    } else if 0 < point && point <= 21 {
        let (whole, part) = digits.split_at(point as usize);
        format!("{whole}.{part}")
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat(-point as usize))
    } else {
        let (first, rest) = digits.split_at(1);
        let dot = if rest.is_empty() { "" } else { "." };
        format!("{first}{dot}{rest}e{:+}", point - 1)
    };
    format!("{sign}{text}")
}
