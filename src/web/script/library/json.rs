//! "JSON".

use crate::script::names::words;
use crate::script::run::convert::{number_of, number_text};
use crate::script::run::objects::{Call, Kind};
use crate::script::run::values::{Fallible, Key, Value};
use crate::script::run::{Basic, Engine};
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;

const DEEPEST: usize = 2000;

/// JSON is strict: no zeros at the start, and digits on both sides of the point.
fn is_plain(number: &[u16]) -> bool {
    let is_digit = |unit: Option<&u16>| unit.is_some_and(|unit| (48..58).contains(unit));
    let number = number.strip_prefix(&[45]).unwrap_or(number);
    let is_long = number.first() == Some(&48) && is_digit(number.get(1));
    let point = number.iter().position(|&unit| unit == 46);
    is_digit(number.first()) && !is_long && point.is_none_or(|at| is_digit(number.get(at + 1)))
}

impl Engine {
    pub(super) fn install_json(&mut self) {
        let json = self.plain();
        self.methods(json, &[("parse", 2, parse), ("stringify", 3, stringify)]);
        self.tag(json, "JSON");
        self.set_hidden(self.global, "JSON", Value::Object(json));
    }

    /// Reads values for the rest of the browser too.
    pub fn read_json(&mut self, text: &Arc<[u16]>) -> Fallible {
        let mut reader = Reader {
            engine: self,
            text,
            at: 0,
        };
        let value = reader.value(0)?;
        reader.skip();
        if reader.at < text.len() {
            return reader.unexpected();
        }
        Ok(value)
    }
}

struct Reader<'a> {
    engine: &'a mut Engine,
    text: &'a [u16],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while matches!(self.text.get(self.at), Some(32 | 9 | 10 | 13)) {
            self.at += 1;
        }
    }

    fn now(&self) -> u8 {
        let unit = self.text.get(self.at).copied().unwrap_or(0);
        u8::try_from(unit).unwrap_or(1)
    }

    fn unexpected<T>(&mut self) -> Fallible<T> {
        let text = match self.text.get(self.at) {
            Some(&unit) => {
                let c = char::from_u32(u32::from(unit)).unwrap_or('?');
                format!("Unexpected token '{c}' in JSON at position {}", self.at)
            }
            None => "Unexpected end of JSON input".into(),
        };
        self.engine.fail(Basic::SyntaxError, &text)
    }

    fn word(&mut self, word: &str, value: Value) -> Fallible {
        for byte in word.bytes() {
            if self.now() != byte {
                return self.unexpected();
            }
            self.at += 1;
        }
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Fallible {
        self.skip();
        if depth > DEEPEST {
            return self
                .engine
                .fail(Basic::RangeError, "JSON is nested too deep");
        }
        match self.now() {
            b'"' => {
                let units = self.text()?;
                Ok(self.engine.units(units))
            }
            b'{' => {
                self.at += 1;
                let object = self.engine.plain();
                self.skip();
                if self.now() == b'}' {
                    self.at += 1;
                    return Ok(Value::Object(object));
                }
                loop {
                    self.skip();
                    if self.now() != b'"' {
                        return self.unexpected();
                    }
                    let name = self.text()?;
                    let name = self.engine.names.add(&name);
                    let key = self.engine.name_key(name);
                    self.skip();
                    if self.now() != b':' {
                        return self.unexpected();
                    }
                    self.at += 1;
                    let value = self.value(depth + 1)?;
                    self.engine.put(object, key, value);
                    self.skip();
                    match self.now() {
                        b',' => self.at += 1,
                        b'}' => {
                            self.at += 1;
                            return Ok(Value::Object(object));
                        }
                        _ => return self.unexpected(),
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.skip();
                if self.now() == b']' {
                    self.at += 1;
                    return Ok(self.engine.list(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.skip();
                    match self.now() {
                        b',' => self.at += 1,
                        b']' => {
                            self.at += 1;
                            return Ok(self.engine.list(items));
                        }
                        _ => return self.unexpected(),
                    }
                }
            }
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'n' => self.word("null", Value::Null),
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                while matches!(self.now(), b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    self.at += 1;
                }
                let digits = &self.text[start..self.at];
                let number = number_of(digits);
                if number.is_nan() || !is_plain(digits) {
                    self.at = start;
                    return self.unexpected();
                }
                Ok(Value::number(number))
            }
            _ => self.unexpected(),
        }
    }

    fn text(&mut self) -> Fallible<Vec<u16>> {
        self.at += 1;
        let start = self.at;
        // Most texts have nothing special.
        while let Some(&unit) = self.text.get(self.at)
            && unit != 34
            && unit != 92
            && unit >= 32
        {
            self.at += 1;
        }
        let mut units = self.text[start..self.at].to_vec();
        loop {
            let Some(&unit) = self.text.get(self.at) else {
                return self.unexpected();
            };
            match unit {
                34 => {
                    self.at += 1;
                    return Ok(units);
                }
                92 => {
                    self.at += 1;
                    let unit = match self.now() {
                        b'n' => 10,
                        b't' => 9,
                        b'r' => 13,
                        b'b' => 8,
                        b'f' => 12,
                        byte @ (b'"' | b'\\' | b'/') => u16::from(byte),
                        b'u' => {
                            let digits = self.text.get(self.at + 1..self.at + 5);
                            let code = digits.and_then(|digits| {
                                digits.iter().try_fold(0, |code: u32, &digit| {
                                    let digit = char::from_u32(u32::from(digit))?;
                                    Some(code * 16 + digit.to_digit(16)?)
                                })
                            });
                            let Some(code) = code else {
                                return self.unexpected();
                            };
                            self.at += 4;
                            code as u16
                        }
                        _ => return self.unexpected(),
                    };
                    units.push(unit);
                }
                0..32 => return self.unexpected(),
                unit => units.push(unit),
            }
            self.at += 1;
        }
    }
}

fn parse(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let letters = engine.letters(text);
    let value = engine.read_json(&letters)?;
    let change = call.get(engine, 1);
    if !engine.is_function(change) {
        return Ok(value);
    }
    let holder = engine.plain();
    engine.put_name(holder, words::EMPTY_TEXT, value);
    let helper = engine.helper("reviveJson");
    let empty = engine.text("");
    let given = [Value::Object(holder), empty, change];
    engine.call(helper, Value::Undefined, &given)
}

struct Writer<'a> {
    engine: &'a mut Engine,
    out: Vec<u16>,
    indent: Vec<u16>,
    depth: usize,
    change: Value,
    only: Option<Vec<Key>>,
    /// The objects that it is in, to notice circles.
    around: Vec<Value>,
}

pub fn quote(units: &[u16], out: &mut Vec<u16>) {
    out.push(34);
    for (at, &unit) in units.iter().enumerate() {
        let is_lonely = match unit & 0xFC00 {
            0xD800 => units.get(at + 1).is_none_or(|next| next & 0xFC00 != 0xDC00),
            0xDC00 => at == 0 || units[at - 1] & 0xFC00 != 0xD800,
            _ => false,
        };
        let short = match unit {
            34 => b'"',
            92 => b'\\',
            10 => b'n',
            13 => b'r',
            9 => b't',
            8 => b'b',
            12 => b'f',
            _ => 0,
        };
        if short != 0 {
            out.extend([92, u16::from(short)]);
        } else if unit < 32 || is_lonely {
            out.extend(format!("\\u{unit:04x}").encode_utf16());
        } else {
            out.push(unit);
        }
    }
    out.push(34);
}

impl Writer<'_> {
    fn line(&mut self) {
        if !self.indent.is_empty() {
            self.out.push(10);
            for _ in 0..self.depth {
                self.out.extend_from_slice(&self.indent);
            }
        }
    }

    fn word(&mut self, word: &str) {
        self.out.extend(word.encode_utf16());
    }

    /// Writes a value. Returns whether there is one at all.
    fn value(&mut self, holder: Value, key: Key, mut value: Value) -> Fallible<bool> {
        if let Value::Object(_) = value {
            let method = self.engine.get_name(value, words::TO_JSON)?;
            if self.engine.is_function(method) {
                let key = self.engine.key_value(key);
                value = self.engine.call(method, value, &[key])?;
            }
        }
        if !matches!(self.change, Value::Undefined) {
            let key = self.engine.key_value(key);
            value = self.engine.call(self.change, holder, &[key, value])?;
        }
        if let Kind::Wrapped(inner) = self.engine.kind(value) {
            value = *inner;
        }
        match value {
            Value::Undefined | Value::Symbol(_) | Value::Hole => return Ok(false),
            Value::Null => self.word("null"),
            Value::Bool(true) => self.word("true"),
            Value::Bool(false) => self.word("false"),
            Value::Int(number) => self.word(&format!("{number}")),
            Value::Number(number) if number.is_finite() => self.word(&number_text(number)),
            Value::Number(_) => self.word("null"),
            Value::Text(text) => {
                let letters = self.engine.letters(text);
                quote(&letters, &mut self.out);
            }
            Value::Object(_) if self.engine.is_function(value) => return Ok(false),
            Value::Object(id) => {
                let is_inside = self.around.iter().any(|v| v.object() == Some(id));
                if is_inside || self.around.len() > DEEPEST {
                    return self
                        .engine
                        .type_error("Converting circular structure to JSON");
                }
                self.around.push(value);
                self.depth += 1;
                self.object(value)?;
                self.around.pop();
            }
        }
        Ok(true)
    }

    fn object(&mut self, value: Value) -> Fallible<()> {
        let Value::Object(id) = value else {
            return Ok(());
        };
        let target = match self.engine.kind(value) {
            Kind::Proxy(target, _) => *target,
            _ => value,
        };
        let is_list = matches!(self.engine.kind(target), Kind::List(_));
        self.out.push(u16::from(if is_list { b'[' } else { b'{' }));
        let mut is_first = true;
        if is_list {
            let items = self.engine.list_of(value)?;
            for (at, item) in items.into_iter().enumerate() {
                if !is_first {
                    self.out.push(u16::from(b','));
                }
                is_first = false;
                self.line();
                if !self.value(value, Key::Index(at as u32), item)? {
                    self.word("null");
                }
            }
        } else {
            let keys = match &self.only {
                Some(only) => only.clone(),
                None => self.engine.own_names(id)?,
            };
            for key in keys {
                let start = self.out.len();
                if !is_first {
                    self.out.push(u16::from(b','));
                }
                self.line();
                let name = self.engine.key_value(key);
                if let Value::Text(name) = name {
                    let name = self.engine.letters(name);
                    quote(&name, &mut self.out);
                }
                self.out.push(u16::from(b':'));
                if !self.indent.is_empty() {
                    self.out.push(32);
                }
                let item = self.engine.get(value, key)?;
                if self.value(value, key, item)? {
                    is_first = false;
                } else {
                    self.out.truncate(start);
                }
            }
        }
        self.depth -= 1;
        if !is_first {
            self.line();
        }
        self.out.push(u16::from(if is_list { b']' } else { b'}' }));
        Ok(())
    }
}

fn stringify(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let change = call.get(engine, 1);
    let only = if matches!(engine.kind(change), Kind::List(_)) {
        let mut only = Vec::new();
        for item in engine.list_of(change)? {
            only.push(engine.to_key(item)?);
        }
        Some(only)
    } else {
        None
    };
    let mut indent = call.get(engine, 2);
    if let Kind::Wrapped(inner) = engine.kind(indent) {
        indent = *inner;
    }
    let indent = match indent {
        Value::Int(count) => alloc::vec![32; count.clamp(0, 10) as usize],
        Value::Text(text) => {
            let letters = engine.letters(text);
            letters[..letters.len().min(10)].to_vec()
        }
        _ => Vec::new(),
    };
    let change = if engine.is_function(change) {
        change
    } else {
        Value::Undefined
    };
    let holder = if matches!(change, Value::Undefined) {
        Value::Undefined
    } else {
        let holder = engine.plain();
        engine.put_name(holder, words::EMPTY_TEXT, value);
        Value::Object(holder)
    };
    let mut writer = Writer {
        engine,
        out: Vec::new(),
        indent,
        depth: 0,
        change,
        only,
        around: Vec::new(),
    };
    let key = Key::Name(words::EMPTY_TEXT);
    if !writer.value(holder, key, value)? {
        return Ok(Value::Undefined);
    }
    let out = writer.out;
    Ok(engine.units(out))
}
