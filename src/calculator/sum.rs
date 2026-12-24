//! Works out what someone has typed, like 2+3×(4−1).
//!
//! Times and divided come before plus and minus, and powers before both. Percent
//! after plus or minus is a part of what stands before that: 200+10% is 220.

use super::number::{Number, Problem};
use alloc::string::String;
use alloc::vec::Vec;

/// Brackets inside of brackets need room on the stack.
const DEEPEST: usize = 64;

/// A result, and how it was written. What follows goes on with the exact number.
#[derive(Clone)]
pub struct Answer {
    pub text: String,
    pub number: Number,
}

struct Reader<'a> {
    characters: Vec<char>,
    at: usize,
    depth: usize,
    answer: Option<&'a Answer>,
}

/// Works out `text`. If that begins with the answer from before, all digits of that
/// one count.
pub fn result(text: &str, answer: Option<&Answer>) -> Result<Number, Problem> {
    let mut reader = Reader {
        characters: text.chars().collect(),
        at: 0,
        depth: 0,
        answer,
    };
    let number = reader.sum()?;
    // Brackets at the end can be missing, but nothing can be left over.
    if reader.at < reader.characters.len() {
        return Err(Problem::NotDone);
    }
    Ok(number)
}

impl Reader<'_> {
    fn next(&self) -> Option<char> {
        self.characters.get(self.at).copied()
    }

    /// Goes past this character if it is the next one.
    fn take(&mut self, character: char) -> bool {
        let is_it = self.next() == Some(character);
        self.at += usize::from(is_it);
        is_it
    }

    fn sum(&mut self) -> Result<Number, Problem> {
        let mut sum = self.product()?.0;
        loop {
            let is_minus = match self.next() {
                Some('+') => false,
                Some('−') => true,
                _ => return Ok(sum),
            };
            self.at += 1;
            let (mut part, is_percent) = self.product()?;
            if is_percent {
                part = sum.times(part)?;
            }
            sum = sum.add(if is_minus { part.negative() } else { part })?;
        }
    }

    /// Also returns whether this is nothing but a number of percent.
    fn product(&mut self) -> Result<(Number, bool), Problem> {
        let (mut product, mut is_percent) = self.signed()?;
        loop {
            match self.next() {
                Some('×') => {
                    self.at += 1;
                    product = product.times(self.signed()?.0)?;
                }
                Some('÷') => {
                    self.at += 1;
                    product = product.divided_by(self.signed()?.0)?;
                }
                // Something like 2(3+4) or 2π.
                Some('(' | '√' | 'π' | '0'..='9' | '.') => {
                    product = product.times(self.signed()?.0)?;
                }
                _ => return Ok((product, is_percent)),
            }
            is_percent = false;
        }
    }

    fn signed(&mut self) -> Result<(Number, bool), Problem> {
        // The answer from before is one number, also with its minus.
        if self.answer_length().is_none() && self.take('−') {
            self.go_deeper()?;
            let (number, is_percent) = self.signed()?;
            self.depth -= 1;
            return Ok((number.negative(), is_percent));
        }
        self.power()
    }

    fn power(&mut self) -> Result<(Number, bool), Problem> {
        let mut number = self.single()?;
        let mut is_percent = false;
        loop {
            if self.take('²') {
                number = number.times(number)?;
                is_percent = false;
            } else if self.take('%') {
                number = number.times(Number::parse("0.01")?)?;
                is_percent = true;
            } else {
                break;
            }
        }
        if self.take('^') {
            self.go_deeper()?;
            let power = self.signed()?.0;
            self.depth -= 1;
            return Ok((number.power(power)?, false));
        }
        Ok((number, is_percent))
    }

    fn single(&mut self) -> Result<Number, Problem> {
        if let Some(length) = self.answer_length() {
            self.at += length;
            return self
                .answer
                .map_or(Ok(Number::ZERO), |answer| Ok(answer.number));
        }
        self.go_deeper()?;
        let number = if self.take('(') {
            let number = self.sum()?;
            if !self.take(')') && self.next().is_some() {
                return Err(Problem::NotDone);
            }
            number
        } else if self.take('√') {
            self.single()?.root()?
        } else if self.take('π') {
            Number::PI
        } else {
            self.number()?
        };
        self.depth -= 1;
        Ok(number)
    }

    fn number(&mut self) -> Result<Number, Problem> {
        let start = self.at;
        while let Some('0'..='9' | '.') = self.next() {
            self.at += 1;
        }
        // Only answers have a power like this.
        if self.at > start && self.take('e') {
            self.take('−');
            while let Some('0'..='9') = self.next() {
                self.at += 1;
            }
        }
        let text: String = self.characters[start..self.at].iter().collect();
        Number::parse(&text)
    }

    /// How long the answer from before is, if that is what comes next.
    fn answer_length(&self) -> Option<usize> {
        let answer = self.answer.filter(|_| self.at == 0)?;
        let length = answer.text.chars().count();
        let is_there = answer
            .text
            .chars()
            .eq(self.characters.iter().copied().take(length));
        let goes_on = matches!(self.characters.get(length), Some('0'..='9' | '.' | 'e'));
        (is_there && !goes_on).then_some(length)
    }

    fn go_deeper(&mut self) -> Result<(), Problem> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Problem::NotDone);
        }
        Ok(())
    }
}
