//! Tools for the parts of the engine that are scripts themselves. Pages never see
//! them.

use super::bytes::plain;
use super::texts::point;
use crate::script::run::objects::{ACCESSOR, Call, HIDDEN, Kind};
use crate::script::run::promises::{Promise, State};
use crate::script::run::values::{Fallible, Value};
use crate::script::run::{Basic, Engine};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

/// Letters that stay in addresses, besides normal letters and digits.
const FREE: &str = "-_.!~*'()";
const PARTS: &str = ";/?:@&=+$,#";

impl Engine {
    /// The object with all tools.
    pub(super) fn install_helpers(&mut self) -> Value {
        let tools = self.plain();
        self.methods(
            tools,
            &[
                ("add", 2, add),
                ("helper", 2, helper),
                ("basic", 2, basic),
                ("kind", 1, kind),
                ("becomePromise", 1, become_promise),
                ("peek", 1, peek),
                ("sort", 1, sort),
                ("compare", 2, compare),
                ("log", 1, log),
                ("clock", 0, clock),
                ("toBytes", 1, to_bytes),
                ("toText", 1, to_text),
                ("wrap", 1, wrap),
                ("unwrap", 1, unwrap),
                ("fixed", 2, fixed),
            ],
        );
        for (name, basic) in [
            ("cursor", Basic::Cursor),
            ("generator", Basic::Generator),
            ("views", Basic::Views),
        ] {
            let prototype = Value::Object(self.basic(basic));
            self.put_str(tools, name, prototype);
        }
        for name in ["then", "values"] {
            let value = self.helper(name);
            self.put_str(tools, name, value);
        }
        let page = self.install_page();
        self.put_str(tools, "page", page);
        self.methods(
            self.global,
            &[
                ("encodeURIComponent", 1, encode_part),
                ("encodeURI", 1, encode_all),
                ("decodeURIComponent", 1, decode_part),
                ("decodeURI", 1, decode_all),
                ("escape", 1, escape),
                ("unescape", 1, unescape),
            ],
        );
        Value::Object(tools)
    }
}

/// Copies everything of one object to another, as built-in things.
fn add(engine: &mut Engine, call: Call) -> Fallible {
    let (Value::Object(to), Value::Object(from)) = (call.get(engine, 0), call.get(engine, 1))
    else {
        return Ok(Value::Undefined);
    };
    for key in engine.own_keys(from)? {
        if let Some(property) = engine.own(from, key) {
            let flags = property.flags & ACCESSOR | HIDDEN;
            engine.object_mut(to).table.set(key, property.value, flags);
        }
    }
    Ok(Value::Object(to))
}

/// Tells the engine about a function that it needs.
fn helper(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    let function = call.get(engine, 1);
    for known in [
        "asyncGenerator",
        "asyncFrom",
        "import",
        "reviveJson",
        "event",
        "timer",
        "answer",
        "observed",
        "react",
        "failure",
        "frame",
        "layout",
        "loaded",
        "failed",
    ] {
        if known == name {
            engine.helpers.insert(known, function);
            return Ok(function);
        }
    }
    engine.type_error("the engine does not know this helper")
}

/// Changes the prototype that the engine gives to something.
fn basic(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    let basic = match name.as_str() {
        "Promise" => Basic::Promise,
        _ => return engine.type_error("the engine does not know this"),
    };
    if let Value::Object(id) = call.get(engine, 1) {
        engine.basics[basic as usize] = id;
    }
    Ok(Value::Undefined)
}

fn kind(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let name = match engine.kind(value) {
        Kind::List(_) => "List",
        Kind::Given(_) => "Given",
        Kind::Function(_) | Kind::Native(..) | Kind::Bound(_) => "Function",
        Kind::Error => "Error",
        Kind::Wrapped(_) => "Wrapped",
        Kind::Date(_) => "Date",
        Kind::Pattern(_) => "Pattern",
        Kind::Map(_) => "Map",
        Kind::Set(_) => "Set",
        Kind::Promise(_) => "Promise",
        Kind::Proxy(..) => "Proxy",
        Kind::Bytes(_) => "Bytes",
        Kind::View(_) => "View",
        Kind::Node(_) => "Node",
        Kind::Special(_) => "Special",
        _ => "Plain",
    };
    Ok(engine.text(name))
}

/// Turns a new object of a class into a promise. Returns what decides about it.
fn become_promise(engine: &mut Engine, call: Call) -> Fallible {
    let Value::Object(id) = call.get(engine, 0) else {
        return engine.type_error("Promise needs an object");
    };
    engine.object_mut(id).kind = Kind::Promise(Box::new(Promise::new()));
    let (resolve, reject) = engine.resolvers(id);
    Ok(engine.list(Vec::from([resolve, reject])))
}

/// How a promise is doing, for the console.
fn peek(engine: &mut Engine, call: Call) -> Fallible {
    let state = match engine.kind(call.get(engine, 0)) {
        Kind::Promise(promise) => match promise.state {
            State::Waiting => "waiting",
            State::Done => "done",
            State::Failed => "failed",
        },
        _ => "",
    };
    Ok(engine.text(state))
}

/// Puts a list in order without asking a function.
fn sort(engine: &mut Engine, call: Call) -> Fallible {
    let list = call.get(engine, 0);
    let mut items = engine.list_of(list)?;
    engine.sort_plain(&mut items)?;
    Ok(engine.list(items))
}

fn compare(engine: &mut Engine, call: Call) -> Fallible {
    let one = engine.to_text(call.get(engine, 0))?;
    let two = engine.to_text(call.get(engine, 1))?;
    let (one, two) = (engine.letters(one), engine.letters(two));
    Ok(Value::Int(super::texts::compare_words(&one, &two)))
}

fn log(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    // Pages that write all the time should not fill the memory.
    if engine.messages.len() < 1000 {
        engine.messages.push(text);
    }
    Ok(Value::Undefined)
}

/// Milliseconds since the page started.
fn clock(engine: &mut Engine, _: Call) -> Fallible {
    Ok(Value::number(engine.clock.since() as f64))
}

fn to_bytes(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    Ok(engine.new_byte_list(text.into_bytes()))
}

fn to_text(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let text = plain(engine.bytes_of(value).unwrap_or(&[]));
    Ok(engine.text(&text))
}

/// Writes bytes with 64 different letters. Every letter of the text is one byte.
fn wrap(engine: &mut Engine, call: Call) -> Fallible {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let text = engine.to_text(call.get(engine, 0))?;
    let units = engine.letters(text);
    if units.iter().any(|&unit| unit > 255) {
        return Ok(Value::Null);
    }
    let mut out = Vec::with_capacity(units.len() * 4 / 3 + 4);
    for part in units.chunks(3) {
        let get = |at: usize| u32::from(part.get(at).copied().unwrap_or(0));
        let bits = get(0) << 16 | get(1) << 8 | get(2);
        for at in 0..4 {
            let letter = LETTERS[(bits >> (18 - at * 6) & 63) as usize];
            out.push(u16::from(if at <= part.len() { letter } else { b'=' }));
        }
    }
    Ok(engine.units(out))
}

fn unwrap(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let units = engine.letters(text);
    let mut out = Vec::with_capacity(units.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for &unit in units.iter() {
        let value = match u8::try_from(unit).unwrap_or(0) {
            byte @ b'A'..=b'Z' => byte - b'A',
            byte @ b'a'..=b'z' => byte - b'a' + 26,
            byte @ b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Ok(Value::Null),
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count & 255) as u16);
        }
    }
    Ok(engine.units(out))
}

/// A number with so many digits behind the point.
fn fixed(engine: &mut Engine, call: Call) -> Fallible {
    let number = engine.to_number(call.get(engine, 0))?;
    let count = engine.to_whole(call.get(engine, 1))?;
    let text = super::numbers::fixed(number, count.clamp(0.0, 100.0) as usize);
    Ok(engine.text(&text))
}

fn encode(engine: &mut Engine, call: Call, free: &[&str]) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let units = engine.letters(text);
    let mut out = String::with_capacity(units.len());
    let mut at = 0;
    while at < units.len() {
        let (code, size) = point(&units, at);
        at += size;
        let Some(c) = char::from_u32(code) else {
            return engine.fail(Basic::Error, "URI malformed");
        };
        if c.is_ascii_alphanumeric() || free.iter().any(|free| free.contains(c)) {
            out.push(c);
            continue;
        }
        let mut bytes = [0; 4];
        for byte in c.encode_utf8(&mut bytes).bytes() {
            out.push_str(&alloc::format!("%{byte:02X}"));
        }
    }
    Ok(engine.text(&out))
}

fn encode_part(engine: &mut Engine, call: Call) -> Fallible {
    encode(engine, call, &[FREE])
}

fn encode_all(engine: &mut Engine, call: Call) -> Fallible {
    encode(engine, call, &[FREE, PARTS])
}

/// The number that some letters write, each standing for 16 times the next.
fn hex(units: &[u16]) -> Option<u32> {
    units.iter().try_fold(0, |code, &unit| {
        let digit = char::from_u32(u32::from(unit))?.to_digit(16)?;
        Some(code * 16 + digit)
    })
}

fn decode(engine: &mut Engine, call: Call, kept: &str) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let units = engine.letters(text);
    if !units.contains(&37) {
        return Ok(Value::Text(text));
    }
    let mut out = Vec::with_capacity(units.len());
    let mut at = 0;
    while at < units.len() {
        if units[at] != 37 {
            out.push(units[at]);
            at += 1;
            continue;
        }
        // All bytes of one character are behind each other.
        let start = at;
        let mut bytes = Vec::new();
        let mut size = 1;
        while bytes.len() < size {
            let byte = (units.get(at) == Some(&37))
                .then(|| units.get(at + 1..at + 3).and_then(hex))
                .flatten();
            let Some(byte) = byte else {
                return engine.fail(Basic::Error, "URI malformed");
            };
            if bytes.is_empty() {
                size = match byte {
                    0xF0.. => 4,
                    0xE0.. => 3,
                    0xC0.. => 2,
                    _ => 1,
                };
            }
            bytes.push(byte as u8);
            at += 3;
        }
        match core::str::from_utf8(&bytes) {
            Ok(text) if text.chars().all(|c| !kept.contains(c)) => out.extend(text.encode_utf16()),
            Ok(_) => out.extend_from_slice(&units[start..at]),
            Err(_) => return engine.fail(Basic::Error, "URI malformed"),
        }
    }
    Ok(engine.units(out))
}

fn decode_part(engine: &mut Engine, call: Call) -> Fallible {
    decode(engine, call, "")
}

fn decode_all(engine: &mut Engine, call: Call) -> Fallible {
    decode(engine, call, PARTS)
}

fn escape(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let mut out = String::new();
    for &unit in engine.letters(text).iter() {
        let c = char::from_u32(u32::from(unit)).unwrap_or('\0');
        if c.is_ascii_alphanumeric() || "@*_+-./".contains(c) && c != '\0' {
            out.push(c);
        } else if unit < 256 {
            out.push_str(&alloc::format!("%{unit:02X}"));
        } else {
            out.push_str(&alloc::format!("%u{unit:04X}"));
        }
    }
    Ok(engine.text(&out))
}

fn unescape(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let units = engine.letters(text);
    let mut out = Vec::with_capacity(units.len());
    let mut at = 0;
    while at < units.len() {
        let is_long = units.get(at + 1) == Some(&117);
        let digits = if is_long {
            at + 2..at + 6
        } else {
            at + 1..at + 3
        };
        let end = digits.end;
        match units.get(digits).and_then(hex) {
            Some(code) if units[at] == 37 => {
                out.push(code as u16);
                at = end;
            }
            _ => {
                out.push(units[at]);
                at += 1;
            }
        }
    }
    Ok(engine.units(out))
}
