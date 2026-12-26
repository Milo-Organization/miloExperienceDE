//! "Number" and "Boolean".

use super::math::{floor, trunc};
use crate::script::run::convert::{number_of, number_text, trim};
use crate::script::run::objects::{Call, Kind};
use crate::script::run::values::{Fallible, Value};
use crate::script::run::{Basic, Engine};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

impl Engine {
    pub(super) fn install_numbers(&mut self) {
        let prototype = self.basic(Basic::Number);
        self.object_mut(prototype).kind = Kind::Wrapped(Value::Int(0));
        let class = self.class("Number", 1, new_number, Basic::Number);
        for (name, value) in [
            ("EPSILON", f64::EPSILON),
            ("MAX_SAFE_INTEGER", 9_007_199_254_740_991.0),
            ("MIN_SAFE_INTEGER", -9_007_199_254_740_991.0),
            ("MAX_VALUE", f64::MAX),
            ("MIN_VALUE", f64::from_bits(1)),
            ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
            ("POSITIVE_INFINITY", f64::INFINITY),
            ("NaN", f64::NAN),
        ] {
            let key = self.str_key(name);
            self.define(class, key, Value::Number(value), 0);
        }
        let global = self.global;
        for (name, value) in [("NaN", f64::NAN), ("Infinity", f64::INFINITY)] {
            let key = self.str_key(name);
            self.define(global, key, Value::Number(value), 0);
        }
        let undefined = self.str_key("undefined");
        self.define(global, undefined, Value::Undefined, 0);
        self.methods(
            class,
            &[
                ("isFinite", 1, is_finite_number),
                ("isInteger", 1, is_whole),
                ("isNaN", 1, is_not_a_number),
                ("isSafeInteger", 1, is_safe),
            ],
        );
        for (name, length, function) in [
            ("parseFloat", 1, parse_float as super::NativeFunction),
            ("parseInt", 2, parse_int),
        ] {
            let function = self.function(name, length, function);
            self.set_hidden(class, name, function);
            self.set_hidden(global, name, function);
        }
        self.methods(global, &[("isFinite", 1, is_finite), ("isNaN", 1, is_nan)]);
        self.methods(
            prototype,
            &[
                ("toExponential", 1, to_exponential),
                ("toFixed", 1, to_fixed),
                ("toPrecision", 1, to_precision),
                ("toString", 1, number_as_text),
                ("valueOf", 0, own_number),
            ],
        );
        let prototype = self.basic(Basic::Boolean);
        self.object_mut(prototype).kind = Kind::Wrapped(Value::Bool(false));
        self.class("Boolean", 1, new_bool, Basic::Boolean);
        self.methods(
            prototype,
            &[("toString", 0, bool_text), ("valueOf", 0, own_bool)],
        );
    }

    fn this_number(&mut self, call: Call) -> Fallible<Value> {
        match (call.this, self.kind(call.this)) {
            (value @ (Value::Int(_) | Value::Number(_)), _)
            | (_, &Kind::Wrapped(value @ (Value::Int(_) | Value::Number(_)))) => Ok(value),
            _ => self.type_error("Number.prototype method called on something else"),
        }
    }
}

fn new_number(engine: &mut Engine, call: Call) -> Fallible {
    let number = if call.count == 0 {
        Value::Int(0)
    } else {
        engine.to_numeric(call.get(engine, 0))?
    };
    if call.is_new() {
        return engine.new_for(call.new_target, Basic::Number, Kind::Wrapped(number));
    }
    Ok(number)
}

fn new_bool(engine: &mut Engine, call: Call) -> Fallible {
    let value = Value::Bool(engine.is_true(call.get(engine, 0)));
    if call.is_new() {
        return engine.new_for(call.new_target, Basic::Boolean, Kind::Wrapped(value));
    }
    Ok(value)
}

fn own_bool(engine: &mut Engine, call: Call) -> Fallible {
    match (call.this, engine.kind(call.this)) {
        (value @ Value::Bool(_), _) | (_, &Kind::Wrapped(value @ Value::Bool(_))) => Ok(value),
        _ => engine.type_error("Boolean.prototype method called on something else"),
    }
}

fn bool_text(engine: &mut Engine, call: Call) -> Fallible {
    let value = own_bool(engine, call)?;
    engine.to_text(value).map(Value::Text)
}

fn own_number(engine: &mut Engine, call: Call) -> Fallible {
    engine.this_number(call)
}

fn plain_number(engine: &Engine, call: Call) -> Option<f64> {
    match call.get(engine, 0) {
        Value::Int(number) => Some(f64::from(number)),
        Value::Number(number) => Some(number),
        _ => None,
    }
}

fn is_finite_number(engine: &mut Engine, call: Call) -> Fallible {
    let number = plain_number(engine, call);
    Ok(Value::Bool(number.is_some_and(f64::is_finite)))
}

fn is_whole(engine: &mut Engine, call: Call) -> Fallible {
    let number = plain_number(engine, call);
    let is_whole = number.is_some_and(|n| n.is_finite() && trunc(n) == n);
    Ok(Value::Bool(is_whole))
}

fn is_safe(engine: &mut Engine, call: Call) -> Fallible {
    let number = plain_number(engine, call);
    let is_safe = number.is_some_and(|n| trunc(n) == n && n.abs() < 9_007_199_254_740_992.0);
    Ok(Value::Bool(is_safe))
}

fn is_not_a_number(engine: &mut Engine, call: Call) -> Fallible {
    let number = plain_number(engine, call);
    Ok(Value::Bool(number.is_some_and(f64::is_nan)))
}

fn is_finite(engine: &mut Engine, call: Call) -> Fallible {
    let number = engine.to_number(call.get(engine, 0))?;
    Ok(Value::Bool(number.is_finite()))
}

fn is_nan(engine: &mut Engine, call: Call) -> Fallible {
    let number = engine.to_number(call.get(engine, 0))?;
    Ok(Value::Bool(number.is_nan()))
}

fn parse_float(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    if let Value::Int(_) = value {
        return Ok(value);
    }
    let text = engine.to_text(value)?;
    let letters = engine.letters(text);
    let text = trim(&letters, true, false);
    let is = |at: usize, c: u8| text.get(at) == Some(&u16::from(c));
    let mut at = usize::from(is(0, b'-') || is(0, b'+'));
    let infinity: Vec<u16> = "Infinity".encode_utf16().collect();
    if text[at..].starts_with(&infinity) {
        let sign = if is(0, b'-') { -1.0 } else { 1.0 };
        return Ok(Value::Number(f64::INFINITY * sign));
    }
    let digits = |mut at: usize| {
        while text.get(at).is_some_and(|unit| (48..58).contains(unit)) {
            at += 1;
        }
        at
    };
    let start = at;
    at = digits(at);
    let mut count = at - start;
    if is(at, b'.') {
        let end = digits(at + 1);
        count += end - at - 1;
        at = end;
    }
    if count == 0 {
        return Ok(Value::Number(f64::NAN));
    }
    if is(at, b'e') || is(at, b'E') {
        let sign = usize::from(is(at + 1, b'-') || is(at + 1, b'+'));
        let end = digits(at + 1 + sign);
        if end > at + 1 + sign {
            at = end;
        }
    }
    Ok(Value::number(number_of(&text[..at])))
}

fn parse_int(engine: &mut Engine, call: Call) -> Fallible {
    let value = call.get(engine, 0);
    let mut radix = engine.to_bits(call.get(engine, 1))?;
    if let (Value::Int(_), 0 | 10) = (value, radix) {
        return Ok(value);
    }
    let text = engine.to_text(value)?;
    let letters = engine.letters(text);
    let mut text = trim(&letters, true, false);
    let mut is_negative = false;
    if let [first @ (43 | 45), rest @ ..] = text {
        is_negative = *first == 45;
        text = rest;
    }
    if (radix == 0 || radix == 16)
        && let [48, 88 | 120, rest @ ..] = text
    {
        text = rest;
        radix = 16;
    }
    if radix == 0 {
        radix = 10;
    }
    if !(2..=36).contains(&radix) {
        return Ok(Value::Number(f64::NAN));
    }
    let digit = |unit: &u16| char::from_u32(u32::from(*unit))?.to_digit(radix as u32);
    let count = text.iter().take_while(|unit| digit(unit).is_some()).count();
    if count == 0 {
        return Ok(Value::Number(f64::NAN));
    }
    let number = if radix == 10 && count > 15 {
        number_of(&text[..count])
    } else {
        let mut whole: u64 = 0;
        let mut big = 0.0;
        for unit in &text[..count] {
            let digit = u64::from(digit(unit).unwrap_or(0));
            if whole < 1 << 50 {
                whole = whole * radix as u64 + digit;
                big = whole as f64;
            } else {
                big = big * f64::from(radix) + digit as f64;
            }
        }
        big
    };
    Ok(Value::number(if is_negative { -number } else { number }))
}

/// Writes a number in another system, such as with only 0 and 1.
fn in_radix(number: f64, radix: u32) -> String {
    let mut whole = trunc(number.abs());
    let mut part = number.abs() - whole;
    let digit = |digit: f64| char::from_digit(digit as u32, radix).unwrap_or('0');
    let mut digits = Vec::new();
    let base = f64::from(radix);
    while whole >= 1.0 {
        digits.push(digit(whole % base));
        whole = floor(whole / base);
    }
    if digits.is_empty() {
        digits.push('0');
    }
    if number < 0.0 {
        digits.push('-');
    }
    let mut text: String = digits.into_iter().rev().collect();
    if part > 0.0 {
        text.push('.');
        // About as many digits as the number has.
        let mut small = f64::EPSILON * number.abs().max(f64::MIN_POSITIVE) / 2.0;
        while part > small && text.len() < 1100 {
            part *= base;
            small *= base;
            text.push(digit(trunc(part)));
            part -= trunc(part);
        }
    }
    text
}

fn number_as_text(engine: &mut Engine, call: Call) -> Fallible {
    let number = engine.this_number(call)?;
    let radix = match call.get(engine, 0) {
        Value::Undefined => 10.0,
        radix => engine.to_whole(radix)?,
    };
    if !(2.0..=36.0).contains(&radix) {
        let text = "toString() radix must be between 2 and 36";
        return engine.fail(Basic::RangeError, text);
    }
    let value = engine.to_number(number)?;
    if radix == 10.0 || !value.is_finite() {
        return engine.to_text(number).map(Value::Text);
    }
    let text = in_radix(value, radix as u32);
    Ok(engine.text(&text))
}

/// The number, and how many digits a script wants.
fn wanted(engine: &mut Engine, call: Call, least: f64) -> Fallible<(f64, Option<usize>)> {
    let number = engine.this_number(call)?;
    let number = engine.to_number(number)?;
    let count = match call.get(engine, 0) {
        Value::Undefined => None,
        count => {
            let count = engine.to_whole(count)?;
            if !(least..=100.0).contains(&count) {
                let text = "the number of digits must be between 0 and 100";
                return engine.fail(Basic::RangeError, text);
            }
            Some(count as usize)
        }
    };
    Ok((number, count))
}

fn to_fixed(engine: &mut Engine, call: Call) -> Fallible {
    let (number, count) = wanted(engine, call, 0.0)?;
    let count = count.unwrap_or(0);
    let text = if !number.is_finite() || number.abs() >= 1e21 {
        number_text(number)
    } else {
        fixed(number, count)
    };
    Ok(engine.text(&text))
}

/// Writes a number with so many digits behind the point. Numbers in the middle go
/// up, not to the even one.
pub fn fixed(number: f64, count: usize) -> String {
    let mut text = format!("{number:.count$}");
    let exact = format!("{number:.*}", count + 30);
    let (kept, rest) = exact.split_at(exact.len() - 30);
    let rest = rest.trim_start_matches('.');
    if rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0') {
        // Exactly in the middle: count the last digit up if that did not happen.
        let kept = kept.trim_end_matches('.');
        if text == kept {
            let mut digits: Vec<u8> = kept.bytes().collect();
            let mut at = digits.len();
            loop {
                if at == 0 || digits[at - 1] == b'-' {
                    digits.insert(at, b'1');
                    break;
                }
                at -= 1;
                match digits[at] {
                    b'.' => {}
                    b'9' => digits[at] = b'0',
                    _ => {
                        digits[at] += 1;
                        break;
                    }
                }
            }
            text = String::from_utf8(digits).unwrap_or(text);
        }
    }
    if text.starts_with('-') && text.bytes().all(|b| matches!(b, b'-' | b'0' | b'.')) {
        text.remove(0);
        if number < 0.0 {
            text.insert(0, '-');
        }
    }
    text
}

fn exponential(number: f64, count: Option<usize>) -> String {
    let text = match count {
        Some(count) => format!("{number:.count$e}"),
        None => format!("{number:e}"),
    };
    match text.split_once('e') {
        Some((digits, exponent)) if !exponent.starts_with('-') => format!("{digits}e+{exponent}"),
        _ => text,
    }
}

fn to_exponential(engine: &mut Engine, call: Call) -> Fallible {
    let (number, count) = wanted(engine, call, 0.0)?;
    let text = if number.is_finite() {
        exponential(number, count)
    } else {
        number_text(number)
    };
    Ok(engine.text(&text))
}

fn to_precision(engine: &mut Engine, call: Call) -> Fallible {
    let (number, count) = wanted(engine, call, 1.0)?;
    let Some(count) = count.filter(|_| number.is_finite()) else {
        return Ok(engine.text(&number_text(number)));
    };
    let text = exponential(number, Some(count - 1));
    let exponent = text
        .split_once('e')
        .and_then(|(_, e)| e.parse::<i32>().ok());
    let exponent = exponent.unwrap_or(0);
    let text = if exponent < -6 || exponent >= count as i32 {
        text
    } else {
        fixed(number, (count as i32 - 1 - exponent) as usize)
    };
    Ok(engine.text(&text))
}
