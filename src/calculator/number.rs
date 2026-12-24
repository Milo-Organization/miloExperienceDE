//! Decimal numbers with 18 digits, so that 0.1 + 0.2 is 0.3 and not almost that.

use alloc::string::{String, ToString};

/// How many digits a number keeps.
const DIGITS: u32 = 18;
const MOST: i128 = 10i128.pow(DIGITS);
/// How many of them are shown. The others only make sure that those are right.
const SHOWN: u32 = 14;
/// Numbers with more digits before the point than this are too big.
const BIGGEST: i32 = 9999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Something is missing, or makes no sense.
    NotDone,
    DividesByZero,
    TooBig,
    NegativeRoot,
    NotWholePower,
}

impl Problem {
    pub fn text(self) -> &'static str {
        match self {
            Self::NotDone => "Something is missing",
            Self::DividesByZero => "Cannot divide by 0",
            Self::TooBig => "This is too big",
            Self::NegativeRoot => "Negative numbers have no root",
            Self::NotWholePower => "Only whole and half powers work",
        }
    }
}

/// `digits` times ten to the power of `exponent`. Zeros at the end are left out, so
/// that equal numbers look the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Number {
    digits: i128,
    exponent: i32,
}

/// Divides, and rounds to the nearest one.
fn rounded(number: i128, by: i128) -> i128 {
    let half = by / 2 * number.signum();
    (number + half) / by
}

impl Number {
    pub const ZERO: Self = Self {
        digits: 0,
        exponent: 0,
    };
    pub const PI: Self = Self {
        digits: 314_159_265_358_979_324,
        exponent: -17,
    };

    /// Keeps as many digits as there is room for. `digits` may have up to 37 of them.
    fn new(mut digits: i128, mut exponent: i32, room: u32) -> Result<Self, Problem> {
        let most = 10i128.pow(room);
        while digits.abs() >= most {
            // Rounding again and again would add up, so this happens at once.
            let extra = digits.abs().ilog10() + 1 - room;
            digits = rounded(digits, 10i128.pow(extra));
            exponent += extra as i32;
        }
        if digits == 0 {
            return Ok(Self::ZERO);
        }
        while digits % 10 == 0 {
            digits /= 10;
            exponent += 1;
        }
        let number = Self { digits, exponent };
        match number.size() {
            size if size > BIGGEST => Err(Problem::TooBig),
            size if size < -BIGGEST => Ok(Self::ZERO),
            _ => Ok(number),
        }
    }

    /// How many digits there are before the point.
    fn size(self) -> i32 {
        let count = self.digits.unsigned_abs().checked_ilog10();
        count.map_or(0, |count| count as i32 + 1 + self.exponent)
    }

    /// Reads digits with at most one point, and an exponent if there is one.
    pub fn parse(text: &str) -> Result<Self, Problem> {
        let (number, power) = text.split_once('e').unwrap_or((text, "0"));
        let power: i32 = power
            .replace('−', "-")
            .parse()
            .map_err(|_| Problem::NotDone)?;
        let (whole, part) = number.split_once('.').unwrap_or((number, ""));
        if whole.is_empty() && part.is_empty() {
            return Err(Problem::NotDone);
        }
        let mut digits = 0i128;
        let mut exponent = -(part.len() as i32);
        for character in whole.chars().chain(part.chars()) {
            let digit = character.to_digit(10).ok_or(Problem::NotDone)?;
            if digits < MOST * 10 {
                digits = digits * 10 + i128::from(digit);
            } else {
                // There is no room for this one any more.
                exponent += 1;
            }
        }
        exponent = exponent.checked_add(power).ok_or(Problem::TooBig)?;
        Self::new(digits, exponent, DIGITS)
    }

    pub fn negative(self) -> Self {
        Self {
            digits: -self.digits,
            exponent: self.exponent,
        }
    }

    pub fn is_zero(self) -> bool {
        self.digits == 0
    }

    pub fn is_negative(self) -> bool {
        self.digits < 0
    }

    pub fn add(self, other: Self) -> Result<Self, Problem> {
        if self.is_zero() || other.is_zero() {
            return Ok(if self.is_zero() { other } else { self });
        }
        let (high, low) = if self.exponent >= other.exponent {
            (self, other)
        } else {
            (other, self)
        };
        let distance = high.exponent - low.exponent;
        // The digits of the higher one move up to where the other one has its last.
        let room = 36 - high.digits.unsigned_abs().ilog10() as i32;
        if distance <= room {
            let digits = high.digits * 10i128.pow(distance as u32) + low.digits;
            return Self::new(digits, low.exponent, DIGITS);
        }
        // The lower one is too small to change anything.
        Ok(high)
    }

    pub fn times(self, other: Self) -> Result<Self, Problem> {
        let digits = self.digits * other.digits;
        Self::new(digits, self.exponent + other.exponent, DIGITS)
    }

    pub fn divided_by(self, other: Self) -> Result<Self, Problem> {
        if other.is_zero() {
            return Err(Problem::DividesByZero);
        }
        if self.is_zero() {
            return Ok(self);
        }
        let more = 36 - self.digits.unsigned_abs().ilog10();
        let digits = self.digits * 10i128.pow(more);
        let exponent = self.exponent - more as i32 - other.exponent;
        Self::new(digits / other.digits, exponent, DIGITS)
    }

    pub fn root(self) -> Result<Self, Problem> {
        if self.is_negative() {
            return Err(Problem::NegativeRoot);
        }
        if self.is_zero() {
            return Ok(self);
        }
        let mut more = 36 - self.digits.ilog10() as i32;
        // Half of the exponent has to be a whole number.
        if (self.exponent - more) % 2 != 0 {
            more -= 1;
        }
        let digits = self.digits * 10i128.pow(more as u32);
        Self::new(digits.isqrt(), (self.exponent - more) / 2, DIGITS)
    }

    pub fn power(self, power: Self) -> Result<Self, Problem> {
        let two = Self {
            digits: 2,
            exponent: 0,
        };
        let double = power.times(two)?;
        let halves = double.whole().ok_or(Problem::NotWholePower)?;
        let base = if halves % 2 == 0 { self } else { self.root()? };
        let mut left = if halves % 2 == 0 { halves / 2 } else { halves };
        if left < 0 {
            let one = Self {
                digits: 1,
                exponent: 0,
            };
            return base.power_of(-left)?.divided_by_or(one);
        }
        left = left.max(0);
        base.power_of(left)
    }

    /// One divided by this.
    fn divided_by_or(self, one: Self) -> Result<Self, Problem> {
        one.divided_by(self)
    }

    fn power_of(self, mut left: i64) -> Result<Self, Problem> {
        let mut result = Self {
            digits: 1,
            exponent: 0,
        };
        let mut square = self;
        while left > 0 {
            if left % 2 == 1 {
                result = result.times(square)?;
            }
            left /= 2;
            if left > 0 {
                square = square.times(square)?;
            }
        }
        Ok(result)
    }

    fn whole(self) -> Option<i64> {
        if self.is_zero() {
            return Some(0);
        }
        let power = u32::try_from(self.exponent).ok()?;
        let whole = self.digits.checked_mul(10i128.checked_pow(power)?)?;
        i64::try_from(whole).ok()
    }

    /// The number as it can be read again, but for the minus sign.
    pub fn text(self) -> String {
        let shown = Self::new(self.digits, self.exponent, SHOWN).unwrap_or(self);
        let digits = shown.digits.unsigned_abs().to_string();
        let size = shown.size();
        let mut text = String::new();
        if shown.is_negative() {
            text.push('−');
        }
        if shown.is_zero() {
            text.push('0');
        } else if size > SHOWN as i32 + 1 || size < -5 {
            // Too long to write out: one digit before the point, and the power.
            text.push_str(&digits[..1]);
            if digits.len() > 1 {
                text.push('.');
                text.push_str(&digits[1..]);
            }
            text.push('e');
            text.push_str(&(size - 1).to_string().replace('-', "−"));
        } else if size <= 0 {
            text.push_str("0.");
            text.extend(core::iter::repeat_n('0', -size as usize));
            text.push_str(&digits);
        } else if shown.exponent >= 0 {
            text.push_str(&digits);
            text.extend(core::iter::repeat_n('0', shown.exponent as usize));
        } else {
            text.push_str(&digits[..size as usize]);
            text.push('.');
            text.push_str(&digits[size as usize..]);
        }
        text
    }
}
