//! What signs such as "+" and "<" do.

use super::Engine;
use super::convert::Wish;
use super::objects::Kind;
use super::values::{Fallible, Id, Key, Value, symbols};
use crate::script::code::Op;
use crate::script::library::math;
use crate::script::names::words;

impl Engine {
    pub fn add_values(&mut self, left: Value, right: Value) -> Fallible {
        match (left, right) {
            (Value::Int(a), Value::Int(b)) => {
                return Ok(match a.checked_add(b) {
                    Some(sum) => Value::Int(sum),
                    None => Value::Number(f64::from(a) + f64::from(b)),
                });
            }
            (Value::Text(a), Value::Text(b)) => return self.join(a, b),
            _ => {}
        }
        let left = self.to_primitive(left, Wish::None)?;
        let right = self.to_primitive(right, Wish::None)?;
        if matches!(left, Value::Text(_)) || matches!(right, Value::Text(_)) {
            let (left, right) = (self.to_text(left)?, self.to_text(right)?);
            return self.join(left, right);
        }
        let sum = self.to_number(left)? + self.to_number(right)?;
        Ok(Value::number(sum))
    }

    /// All operators between two numbers.
    pub fn calculate(&mut self, op: Op, left: Value, right: Value) -> Fallible {
        if let (Value::Int(a), Value::Int(b)) = (left, right) {
            let quick = match op {
                Op::Subtract => a.checked_sub(b),
                // The product can be -0.
                Op::Multiply if a != 0 && b != 0 => a.checked_mul(b),
                Op::Multiply if a >= 0 && b >= 0 => Some(0),
                Op::Remainder if a >= 0 && b > 0 => Some(a % b),
                Op::Divide if b > 0 && a > 0 && a % b == 0 => Some(a / b),
                Op::And => Some(a & b),
                Op::Or => Some(a | b),
                Op::Xor => Some(a ^ b),
                Op::ShiftLeft => Some(a.wrapping_shl(b as u32)),
                Op::ShiftRight => Some(a.wrapping_shr(b as u32)),
                _ => None,
            };
            if let Some(result) = quick {
                return Ok(Value::Int(result));
            }
        }
        if let Op::And | Op::Or | Op::Xor | Op::ShiftLeft | Op::ShiftRight | Op::ShiftRightPlain =
            op
        {
            let (a, b) = (self.to_bits(left)?, self.to_bits(right)?);
            return Ok(Value::Int(match op {
                Op::And => a & b,
                Op::Or => a | b,
                Op::Xor => a ^ b,
                Op::ShiftLeft => a.wrapping_shl(b as u32),
                Op::ShiftRight => a.wrapping_shr(b as u32),
                _ => {
                    let number = (a as u32).wrapping_shr(b as u32);
                    return Ok(Value::number(f64::from(number)));
                }
            }));
        }
        let (a, b) = (self.to_number(left)?, self.to_number(right)?);
        Ok(Value::number(match op {
            Op::Subtract => a - b,
            Op::Multiply => a * b,
            Op::Divide => a / b,
            Op::Remainder => remainder(a, b),
            _ => math::power(a, b),
        }))
    }

    /// Is the left one smaller? Nothing if they cannot be compared.
    pub fn is_less(&mut self, left: Value, right: Value) -> Fallible<Option<bool>> {
        if let (Value::Int(a), Value::Int(b)) = (left, right) {
            return Ok(Some(a < b));
        }
        let left = self.to_primitive(left, Wish::Number)?;
        let right = self.to_primitive(right, Wish::Number)?;
        if let (Value::Text(a), Value::Text(b)) = (left, right) {
            return Ok(Some(self.letters(a) < self.letters(b)));
        }
        let (a, b) = (self.to_number(left)?, self.to_number(right)?);
        Ok(a.partial_cmp(&b).map(|order| order.is_lt()))
    }

    pub fn compare(&mut self, op: Op, left: Value, right: Value) -> Fallible<bool> {
        if let (Value::Int(a), Value::Int(b)) = (left, right) {
            return Ok(match op {
                Op::Less => a < b,
                Op::LessEqual => a <= b,
                Op::Greater => a > b,
                _ => a >= b,
            });
        }
        Ok(match op {
            Op::Less => self.is_less(left, right)? == Some(true),
            Op::Greater => self.is_less(right, left)? == Some(true),
            Op::LessEqual => self.is_less(right, left)? == Some(false),
            _ => self.is_less(left, right)? == Some(false),
        })
    }

    pub fn is_instance(&mut self, value: Value, class: Value) -> Fallible<bool> {
        if !matches!(class, Value::Object(_)) {
            return self.type_error("Right-hand side of 'instanceof' is not callable");
        }
        if let Some(method) = self.method(class, Key::Symbol(symbols::HAS_INSTANCE))?
            && !self.is_helper(method, "isInstance")
        {
            let answer = self.call(method, class, &[value])?;
            return Ok(self.is_true(answer));
        }
        if !self.is_function(class) {
            return self.type_error("Right-hand side of 'instanceof' is not callable");
        }
        self.is_made_by(value, class)
    }

    /// The same without asking the class.
    pub fn is_made_by(&mut self, value: Value, class: Value) -> Fallible<bool> {
        if let Kind::Bound(bound) = self.kind(class) {
            let function = bound.function;
            return self.is_instance(value, function);
        }
        let Value::Object(id) = value else {
            return Ok(false);
        };
        let prototype = self.get_name(class, words::PROTOTYPE)?;
        let Value::Object(prototype) = prototype else {
            return self.type_error("Function has non-object prototype in instanceof check");
        };
        let mut next = self.prototype_of(id)?;
        while let Some(id) = next {
            if id == prototype {
                return Ok(true);
            }
            next = self.prototype_of(id)?;
        }
        Ok(false)
    }

    pub fn prototype_of(&mut self, id: Id) -> Fallible<Option<Id>> {
        if let Kind::Proxy(target, handler) = *self.kind(Value::Object(id)) {
            return self.proxy_prototype(target, handler);
        }
        Ok(self.object(id).prototype)
    }

    pub fn is_in(&mut self, key: Value, object: Value) -> Fallible<bool> {
        let Value::Object(id) = object else {
            return self.type_error("Cannot use 'in' operator to search for a key in a value");
        };
        let key = self.to_key(key)?;
        self.has(id, key)
    }
}

/// What is left after dividing, with the sign of the first number.
pub fn remainder(a: f64, b: f64) -> f64 {
    a % b
}
