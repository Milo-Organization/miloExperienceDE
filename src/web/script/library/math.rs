//! "Math", and the functions behind it.

use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};

// These come with the compiler, for programs without a system library.
unsafe extern "C" {
    safe fn expm1(x: f64) -> f64;
    safe fn log(x: f64) -> f64;
    safe fn log2(x: f64) -> f64;
    safe fn log10(x: f64) -> f64;
    safe fn log1p(x: f64) -> f64;
    safe fn pow(x: f64, y: f64) -> f64;
    safe fn sqrt(x: f64) -> f64;
    safe fn cbrt(x: f64) -> f64;
    safe fn sin(x: f64) -> f64;
    safe fn cos(x: f64) -> f64;
    safe fn tan(x: f64) -> f64;
    safe fn asin(x: f64) -> f64;
    safe fn acos(x: f64) -> f64;
    safe fn atan(x: f64) -> f64;
    safe fn atan2(y: f64, x: f64) -> f64;
    safe fn sinh(x: f64) -> f64;
    safe fn cosh(x: f64) -> f64;
    safe fn tanh(x: f64) -> f64;
    safe fn asinh(x: f64) -> f64;
    safe fn acosh(x: f64) -> f64;
}

/// Cuts off everything behind the point. This only changes bits, which is fast.
pub fn trunc(x: f64) -> f64 {
    let bits = x.to_bits();
    let exponent = (bits >> 52 & 0x7FF) as i32 - 1023;
    if exponent < 0 {
        return f64::from_bits(bits & 1 << 63);
    }
    if exponent >= 52 {
        return x;
    }
    f64::from_bits(bits & !((1 << (52 - exponent)) - 1))
}

pub fn floor(x: f64) -> f64 {
    let whole = trunc(x);
    if x.is_sign_negative() && whole.to_bits() != x.to_bits() {
        return whole - 1.0;
    }
    whole
}

fn ceil(x: f64) -> f64 {
    -floor(-x)
}

pub fn round(x: f64) -> f64 {
    let whole = floor(x);
    if whole.to_bits() == x.to_bits() || !x.is_finite() {
        return x;
    }
    let result = if x - whole >= 0.5 { whole + 1.0 } else { whole };
    if x.is_sign_negative() && result == 0.0 {
        return -0.0;
    }
    result
}

/// The one of the compiler is off by one at the end too often.
fn exp(x: f64) -> f64 {
    const HIGH: f64 = 6.931_471_803_691_238e-1;
    const LOW: f64 = 1.908_214_929_270_587_7e-10;
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 1.0 {
        return core::f64::consts::E;
    }
    if x > 709.782_712_893_384 {
        return f64::INFINITY;
    }
    if x < -745.133_219_101_941_2 {
        return 0.0;
    }
    // A power of two, and a small rest.
    let times = round(x * core::f64::consts::LOG2_E);
    let (high, low) = (x - times * HIGH, times * LOW);
    let rest = high - low;
    let square = rest * rest;
    let sum = 1.666_666_666_666_660_2e-1
        + square
            * (-2.777_777_777_701_559_3e-3
                + square
                    * (6.613_756_321_437_934e-5
                        + square
                            * (-1.653_390_220_546_525_2e-6 + square * 4.138_136_797_057_238e-8)));
    let c = rest - square * sum;
    let result = 1.0 - ((low - rest * c / (2.0 - c)) - high);
    let times = times as i32;
    // Very small results need two steps.
    let first = times.max(-1000);
    let power = |by: i32| f64::from_bits(((1023 + by) as u64) << 52);
    let by_half = first / 2;
    result * power(by_half) * power(first - by_half) * power((times - first).max(-1000))
}

pub fn power(x: f64, y: f64) -> f64 {
    if y.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
        return f64::NAN;
    }
    // Small whole powers come out exactly this way.
    if (0.0..=64.0).contains(&y) && trunc(y) == y {
        let mut left = y as u32;
        let (mut result, mut square) = (1.0, x);
        while left > 0 {
            if left & 1 == 1 {
                result *= square;
            }
            left >>= 1;
            if left > 0 {
                square *= square;
            }
        }
        return result;
    }
    pow(x, y)
}

fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

fn atanh(x: f64) -> f64 {
    0.5 * log1p(2.0 * x / (1.0 - x))
}

fn fround(x: f64) -> f64 {
    f64::from(x as f32)
}

/// A function that takes one number.
macro_rules! one {
    ($function:expr) => {
        |engine: &mut Engine, call: Call| {
            let number = engine.to_number(call.get(engine, 0))?;
            Ok(Value::number($function(number)))
        }
    };
}

/// The same, but whole numbers stay as they are.
macro_rules! whole {
    ($function:expr) => {
        |engine: &mut Engine, call: Call| {
            let value = call.get(engine, 0);
            if let Value::Int(_) = value {
                return Ok(value);
            }
            let number = engine.to_number(value)?;
            Ok(Value::number($function(number)))
        }
    };
}

impl Engine {
    pub(super) fn install_math(&mut self) {
        let math = self.plain();
        for (name, value) in [
            ("PI", core::f64::consts::PI),
            ("E", core::f64::consts::E),
            ("LN2", core::f64::consts::LN_2),
            ("LN10", core::f64::consts::LN_10),
            ("LOG2E", core::f64::consts::LOG2_E),
            ("LOG10E", core::f64::consts::LOG10_E),
            ("SQRT2", core::f64::consts::SQRT_2),
            ("SQRT1_2", core::f64::consts::FRAC_1_SQRT_2),
        ] {
            let key = self.str_key(name);
            self.define(math, key, Value::Number(value), 0);
        }
        self.methods(
            math,
            &[
                ("abs", 1, one!(f64::abs)),
                ("floor", 1, whole!(floor)),
                ("ceil", 1, whole!(ceil)),
                ("round", 1, whole!(round)),
                ("trunc", 1, whole!(trunc)),
                ("sign", 1, one!(sign)),
                ("sqrt", 1, one!(sqrt)),
                ("cbrt", 1, one!(cbrt)),
                ("exp", 1, one!(exp)),
                ("expm1", 1, one!(expm1)),
                ("log", 1, one!(log)),
                ("log2", 1, one!(log2)),
                ("log10", 1, one!(log10)),
                ("log1p", 1, one!(log1p)),
                ("sin", 1, one!(sin)),
                ("cos", 1, one!(cos)),
                ("tan", 1, one!(tan)),
                ("asin", 1, one!(asin)),
                ("acos", 1, one!(acos)),
                ("atan", 1, one!(atan)),
                ("sinh", 1, one!(sinh)),
                ("cosh", 1, one!(cosh)),
                ("tanh", 1, one!(tanh)),
                ("asinh", 1, one!(asinh)),
                ("acosh", 1, one!(acosh)),
                ("atanh", 1, one!(atanh)),
                ("fround", 1, one!(fround)),
                ("atan2", 2, two_atan),
                ("pow", 2, two_power),
                ("max", 2, max),
                ("min", 2, min),
                ("hypot", 2, hypot),
                ("imul", 2, imul),
                ("clz32", 1, clz32),
                ("random", 0, random),
            ],
        );
        self.tag(math, "Math");
        self.set_hidden(self.global, "Math", Value::Object(math));
    }
}

fn two_atan(engine: &mut Engine, call: Call) -> Fallible {
    let y = engine.to_number(call.get(engine, 0))?;
    let x = engine.to_number(call.get(engine, 1))?;
    Ok(Value::number(atan2(y, x)))
}

fn two_power(engine: &mut Engine, call: Call) -> Fallible {
    let x = engine.to_number(call.get(engine, 0))?;
    let y = engine.to_number(call.get(engine, 1))?;
    Ok(Value::number(power(x, y)))
}

fn best(engine: &mut Engine, call: Call, start: f64, is_max: bool) -> Fallible {
    if let (2, Value::Int(a), Value::Int(b)) =
        (call.count, call.get(engine, 0), call.get(engine, 1))
    {
        return Ok(Value::Int(if is_max { a.max(b) } else { a.min(b) }));
    }
    let mut best = start;
    for at in 0..call.count {
        let number = engine.to_number(call.get(engine, at))?;
        let is_better = if is_max { number > best } else { number < best };
        let is_zero = number == 0.0 && best == 0.0 && number.is_sign_negative() != is_max;
        if (is_better || is_zero || number.is_nan()) && !best.is_nan() {
            best = number;
        }
    }
    Ok(Value::number(best))
}

fn max(engine: &mut Engine, call: Call) -> Fallible {
    best(engine, call, f64::NEG_INFINITY, true)
}

fn min(engine: &mut Engine, call: Call) -> Fallible {
    best(engine, call, f64::INFINITY, false)
}

fn hypot(engine: &mut Engine, call: Call) -> Fallible {
    let mut sum = 0.0;
    for at in 0..call.count {
        let number = engine.to_number(call.get(engine, at))?;
        sum += number * number;
    }
    Ok(Value::number(sqrt(sum)))
}

fn imul(engine: &mut Engine, call: Call) -> Fallible {
    let a = engine.to_bits(call.get(engine, 0))?;
    let b = engine.to_bits(call.get(engine, 1))?;
    Ok(Value::Int(a.wrapping_mul(b)))
}

fn clz32(engine: &mut Engine, call: Call) -> Fallible {
    let bits = engine.to_bits(call.get(engine, 0))?;
    Ok(Value::Int(bits.leading_zeros() as i32))
}

/// A number from 0 to nearly 1.
fn random(_: &mut Engine, _: Call) -> Fallible {
    let bits = uno::random_number() >> 12 | 1023 << 52;
    Ok(Value::number(f64::from_bits(bits) - 1.0))
}
