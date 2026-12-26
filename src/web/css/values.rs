//! Lengths and numbers, and the math that style sheets do with them.

use super::math;
use super::token::{Token, Unit};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// A length that can depend on how much room there is.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Length {
    #[default]
    Auto,
    /// Pixels, and percent of the room.
    Sum(f32, f32),
    Math(Box<Math>),
    /// As narrow as the content can be.
    Least,
    /// As wide as the content wants to be.
    Most,
    /// As wide as the content wants, but not wider than the room.
    Fit,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Math {
    Sum(f32, f32),
    Add(Box<Math>, Box<Math>),
    Times(Box<Math>, f32),
    Min(Vec<Math>),
    Max(Vec<Math>),
}

impl Math {
    fn resolve(&self, room: f32) -> f32 {
        match self {
            Self::Sum(pixels, percent) => pixels + percent * room / 100.0,
            Self::Add(one, two) => one.resolve(room) + two.resolve(room),
            Self::Times(one, factor) => one.resolve(room) * factor,
            Self::Min(all) => {
                let all = all.iter().map(|one| one.resolve(room));
                all.fold(f32::MAX, f32::min)
            }
            Self::Max(all) => {
                let all = all.iter().map(|one| one.resolve(room));
                all.fold(f32::MIN, f32::max)
            }
        }
    }

    fn has_percent(&self) -> bool {
        match self {
            Self::Sum(_, percent) => *percent != 0.0,
            Self::Add(one, two) => one.has_percent() || two.has_percent(),
            Self::Times(one, _) => one.has_percent(),
            Self::Min(all) | Self::Max(all) => all.iter().any(Self::has_percent),
        }
    }
}

pub const ZERO: Length = Length::Sum(0.0, 0.0);
/// Everything that is longer gets cut, so that all sums fit.
const LONGEST: f32 = 1_000_000.0;

/// To whole pixels. Shares of the room get rounded down, so that several of them
/// next to each other still fit.
fn whole(length: f32, has_percent: bool) -> i32 {
    let length = length.clamp(-LONGEST, LONGEST);
    if has_percent {
        math::floor(length + 0.01)
    } else {
        math::round(length)
    }
}

impl Length {
    pub const fn pixels(pixels: f32) -> Self {
        Self::Sum(pixels, 0.0)
    }

    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    pub fn has_percent(&self) -> bool {
        match self {
            Self::Sum(_, percent) => *percent != 0.0,
            Self::Math(math) => math.has_percent(),
            _ => false,
        }
    }

    /// In pixels, or nothing if the content or an unknown room decides.
    pub fn get(&self, room: Option<i32>) -> Option<i32> {
        let has_percent = self.has_percent();
        if has_percent && room.is_none() {
            return None;
        }
        let room = room.unwrap_or(0) as f32;
        match self {
            Self::Sum(pixels, percent) => Some(whole(pixels + percent * room / 100.0, has_percent)),
            Self::Math(math) => Some(whole(math.resolve(room), has_percent)),
            _ => None,
        }
    }

    /// The same, where nothing means zero.
    pub fn or_zero(&self, room: i32) -> i32 {
        self.get(Some(room)).unwrap_or(0)
    }

    /// Times a number, for text that is `times` larger.
    pub fn times(&self, factor: f32) -> Self {
        match self {
            Self::Sum(pixels, percent) => Self::Sum(pixels * factor, percent * factor),
            Self::Math(math) => Self::Math(Box::new(Math::Times(math.clone(), factor))),
            _ => self.clone(),
        }
    }

    fn math(self) -> Option<Math> {
        match self {
            Self::Sum(pixels, percent) => Some(Math::Sum(pixels, percent)),
            Self::Math(math) => Some(*math),
            _ => None,
        }
    }
}

/// What lengths get measured with.
#[derive(Clone, Copy, Debug)]
pub struct Measure {
    /// The size of the text here, and of the whole page.
    pub em: f32,
    pub rem: f32,
    pub line: f32,
    pub window: (f32, f32),
}

impl Measure {
    pub fn pixels(&self, size: f32, unit: Unit) -> Option<f32> {
        let (width, height) = self.window;
        Some(match unit {
            Unit::Px => size,
            Unit::Em => size * self.em,
            Unit::Rem => size * self.rem,
            Unit::Ex => size * self.em * 0.52,
            Unit::Ch => size * self.em * 0.58,
            Unit::Lh => size * self.line,
            Unit::Vw => size * width / 100.0,
            Unit::Vh => size * height / 100.0,
            Unit::Vmin => size * width.min(height) / 100.0,
            Unit::Vmax => size * width.max(height) / 100.0,
            _ => return None,
        })
    }

    /// Reads one length. A number without a unit is only one if it is zero.
    pub fn length(&self, token: &Token) -> Option<Length> {
        match token {
            Token::Number(number) if *number == 0.0 => Some(ZERO),
            Token::Percent(percent) => Some(Length::Sum(0.0, *percent)),
            Token::Size(size, unit) => Some(Length::pixels(self.pixels(*size, *unit)?)),
            Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                "auto" => Some(Length::Auto),
                "min-content" | "-webkit-min-content" => Some(Length::Least),
                "max-content" | "-webkit-max-content" => Some(Length::Most),
                "fit-content" | "-webkit-fit-content" | "-moz-fit-content" => Some(Length::Fit),
                "stretch" | "-webkit-fill-available" | "-moz-available" => {
                    Some(Length::Sum(0.0, 100.0))
                }
                _ => None,
            },
            Token::Function(name, _) if &**name == "fit-content" => Some(Length::Fit),
            Token::Function(name, content) => match self.function(name, content)? {
                Result::Length(Math::Sum(pixels, percent)) => Some(Length::Sum(pixels, percent)),
                Result::Length(math) => Some(Length::Math(Box::new(math))),
                Result::Number(number) => (number == 0.0).then_some(ZERO),
            },
            _ => None,
        }
    }

    /// A length that only depends on the text and the window.
    pub fn size(&self, token: &Token) -> Option<f32> {
        match self.length(token)? {
            Length::Sum(pixels, 0.0) => Some(pixels),
            Length::Math(math) if !math.has_percent() => Some(math.resolve(0.0)),
            _ => None,
        }
    }

    fn function(&self, name: &str, content: &[Token]) -> Option<Result> {
        let mut parts = content.split(|token| token.is_mark(','));
        match name {
            "calc" | "-webkit-calc" => self.sum(content),
            "min" | "max" => {
                let parts: Option<Vec<Result>> = parts.map(|part| self.sum(part)).collect();
                combine(parts?, name == "min")
            }
            "clamp" => {
                let (low, middle, high) = (parts.next()?, parts.next()?, parts.next()?);
                let is_none = |part: &[Token]| matches!(part, [word] if word.is_word("none"));
                let mut result = self.sum(middle)?;
                if !is_none(high) {
                    result = combine(Vec::from([result, self.sum(high)?]), true)?;
                }
                if !is_none(low) {
                    result = combine(Vec::from([self.sum(low)?, result]), false)?;
                }
                Some(result)
            }
            "abs" => match self.sum(content)? {
                Result::Number(number) => Some(Result::Number(number.abs())),
                Result::Length(Math::Sum(pixels, 0.0)) => {
                    Some(Result::Length(Math::Sum(pixels.abs(), 0.0)))
                }
                Result::Length(_) => None,
            },
            "round" => {
                let mut parts = parts.peekable();
                let way = match parts.peek()? {
                    [Token::Word(word)] => {
                        let word = word.clone();
                        parts.next();
                        Some(word)
                    }
                    _ => None,
                };
                let (value, step) = (self.sum(parts.next()?)?, parts.next());
                let step = step.map_or(Some(Result::Number(1.0)), |step| self.sum(step))?;
                let steps = |value: f32, step: f32| {
                    let count = value / step;
                    let count = match way.as_deref() {
                        Some("up") => math::ceil(count),
                        Some("down" | "to-zero") => math::floor(count),
                        _ => math::round(count),
                    };
                    count as f32 * step
                };
                match (value, step) {
                    (Result::Number(value), Result::Number(step)) if step != 0.0 => {
                        Some(Result::Number(steps(value, step)))
                    }
                    (
                        Result::Length(Math::Sum(value, 0.0)),
                        Result::Length(Math::Sum(step, 0.0)),
                    ) if step != 0.0 => Some(Result::Length(Math::Sum(steps(value, step), 0.0))),
                    (value, _) => Some(value),
                }
            }
            _ => None,
        }
    }

    /// Reads parts with "+" and "-" in between.
    fn sum(&self, tokens: &[Token]) -> Option<Result> {
        let mut result: Option<Result> = None;
        let mut start = 0;
        let mut sign = 1.0;
        for (place, token) in tokens.iter().enumerate() {
            let next = match token {
                Token::Mark('+') => 1.0,
                Token::Mark('-') => -1.0,
                _ => continue,
            };
            // A sign can also belong to what comes after it.
            if place == start {
                sign *= next;
                start = place + 1;
                continue;
            }
            let part = self.product(&tokens[start..place])?.times(sign);
            result = Some(add(result, part)?);
            sign = next;
            start = place + 1;
        }
        let part = self.product(&tokens[start..])?.times(sign);
        add(result, part)
    }

    fn product(&self, tokens: &[Token]) -> Option<Result> {
        let mut tokens = tokens.iter();
        let mut result = self.one(tokens.next()?)?;
        while let Some(sign) = tokens.next() {
            let other = self.one(tokens.next()?)?;
            result = match (sign, result, other) {
                (Token::Mark('*'), Result::Number(number), other) => other.times(number),
                (Token::Mark('*'), result, Result::Number(number)) => result.times(number),
                (Token::Mark('/'), result, Result::Number(number)) if number != 0.0 => {
                    result.times(1.0 / number)
                }
                (
                    Token::Mark('/'),
                    Result::Length(Math::Sum(one, 0.0)),
                    Result::Length(Math::Sum(two, 0.0)),
                ) if two != 0.0 => Result::Number(one / two),
                _ => return None,
            };
        }
        Some(result)
    }

    fn one(&self, token: &Token) -> Option<Result> {
        match token {
            Token::Number(number) => Some(Result::Number(*number)),
            Token::Size(size, unit @ (Unit::Deg | Unit::Second | Unit::Fr)) => {
                let _ = unit;
                Some(Result::Number(*size))
            }
            Token::Block('(', content) => self.sum(content),
            Token::Function(name, content) => self.function(name, content),
            Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                "pi" => Some(Result::Number(core::f32::consts::PI)),
                "e" => Some(Result::Number(core::f32::consts::E)),
                "infinity" => Some(Result::Number(LONGEST)),
                "-infinity" => Some(Result::Number(-LONGEST)),
                _ => None,
            },
            _ => self.length(token)?.math().map(Result::Length),
        }
    }
}

/// What some math gives.
#[derive(Clone, Debug)]
enum Result {
    Number(f32),
    Length(Math),
}

impl Result {
    fn times(self, factor: f32) -> Self {
        match self {
            Self::Number(number) => Self::Number(number * factor),
            Self::Length(Math::Sum(pixels, percent)) => {
                Self::Length(Math::Sum(pixels * factor, percent * factor))
            }
            Self::Length(math) if factor == 1.0 => Self::Length(math),
            Self::Length(math) => Self::Length(Math::Times(Box::new(math), factor)),
        }
    }
}

fn add(one: Option<Result>, two: Result) -> Option<Result> {
    match (one, two) {
        (None, two) => Some(two),
        (Some(Result::Number(one)), Result::Number(two)) => Some(Result::Number(one + two)),
        (Some(Result::Length(one)), Result::Length(two)) => {
            Some(Result::Length(match (one, two) {
                (Math::Sum(a, b), Math::Sum(c, d)) => Math::Sum(a + c, b + d),
                (one, two) => Math::Add(Box::new(one), Box::new(two)),
            }))
        }
        // Zero can be a length, too.
        (Some(length), Result::Number(0.0)) => Some(length),
        (Some(Result::Number(0.0)), length) => Some(length),
        _ => None,
    }
}

/// The smallest or the largest of some.
fn combine(all: Vec<Result>, is_least: bool) -> Option<Result> {
    let pick = |numbers: &mut dyn Iterator<Item = f32>| {
        numbers.reduce(|one, two| if is_least { one.min(two) } else { one.max(two) })
    };
    let numbers: Vec<f32> = all
        .iter()
        .filter_map(|one| match one {
            Result::Number(number) => Some(*number),
            Result::Length(_) => None,
        })
        .collect();
    if numbers.len() == all.len() {
        return pick(&mut numbers.into_iter()).map(Result::Number);
    }
    let lengths: Option<Vec<Math>> = all
        .into_iter()
        .map(|one| match one {
            Result::Length(math) => Some(math),
            Result::Number(0.0) => Some(Math::Sum(0.0, 0.0)),
            Result::Number(_) => None,
        })
        .collect();
    let lengths = lengths?;
    if lengths.iter().any(Math::has_percent) {
        return Some(Result::Length(if is_least {
            Math::Min(lengths)
        } else {
            Math::Max(lengths)
        }));
    }
    let pixels = pick(&mut lengths.iter().map(|one| one.resolve(0.0)))?;
    Some(Result::Length(Math::Sum(pixels, 0.0)))
}

/// A number without a unit, which can come from math.
pub fn number_of(token: &Token) -> Option<f32> {
    // Lengths make no sense here, so any size of the text will do.
    let measure = Measure {
        em: 16.0,
        rem: 16.0,
        line: 20.0,
        window: (1000.0, 1000.0),
    };
    match token {
        Token::Number(number) => Some(*number),
        Token::Function(name, content) => match measure.function(name, content)? {
            Result::Number(number) => Some(number),
            Result::Length(_) => None,
        },
        _ => None,
    }
}
