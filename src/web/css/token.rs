//! The smallest parts of style sheets: words, numbers, colors and the like.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// What a length is measured in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Px,
    /// Times the size of the text.
    Em,
    /// Times the size of the text of the whole page.
    Rem,
    /// Times the height of a small letter, or the width of a digit.
    Ex,
    Ch,
    /// Times the height of a line.
    Lh,
    /// In percent of the window.
    Vw,
    Vh,
    Vmin,
    Vmax,
    /// A share of the room that is left in a grid.
    Fr,
    /// Angles, in degrees.
    Deg,
    /// Times, in seconds.
    Second,
    Other,
}

impl Unit {
    pub fn text(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Em => "em",
            Self::Rem => "rem",
            Self::Ex => "ex",
            Self::Ch => "ch",
            Self::Lh => "lh",
            Self::Vw => "vw",
            Self::Vh => "vh",
            Self::Vmin => "vmin",
            Self::Vmax => "vmax",
            Self::Fr => "fr",
            Self::Deg => "deg",
            Self::Second => "s",
            Self::Other => "",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Token {
    Word(Arc<str>),
    /// Text in quotes.
    Text(Arc<str>),
    Url(Arc<str>),
    /// What comes after a "#".
    Hash(Arc<str>),
    Number(f32),
    Percent(f32),
    Size(f32, Unit),
    /// A name in small letters, and everything in its brackets.
    Function(Arc<str>, Vec<Token>),
    /// Everything in brackets, which can be "(", "[" or "{".
    Block(char, Vec<Token>),
    /// Any other character.
    Mark(char),
}

impl Token {
    pub fn is_word(&self, wanted: &str) -> bool {
        matches!(self, Self::Word(word) if word.eq_ignore_ascii_case(wanted))
    }

    pub fn is_mark(&self, wanted: char) -> bool {
        matches!(self, Self::Mark(mark) if *mark == wanted)
    }
}

/// More brackets inside of each other than this do not get read.
const DEEPEST: usize = 32;

pub fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '-' || c == '\\' || !c.is_ascii()
}

pub fn is_name(c: char) -> bool {
    is_name_start(c) || c.is_ascii_digit()
}

/// Reads a name, in which "\" lets any character be a part of it. Returns the
/// rest after it, too.
pub fn name(text: &str) -> (String, &str) {
    let mut result = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '\\' {
            let (escaped, after) = escape(&rest[1..]);
            result.extend(escaped);
            rest = after;
        } else if is_name(c) {
            result.push(c);
            rest = &rest[c.len_utf8()..];
        } else {
            break;
        }
    }
    (result, rest)
}

/// What comes after a "\": a number of a character, or the character itself.
fn escape(text: &str) -> (Option<char>, &str) {
    let digits = text.bytes().take(6).take_while(u8::is_ascii_hexdigit);
    let count = digits.count();
    if count > 0 {
        let number = u32::from_str_radix(&text[..count], 16).unwrap_or(0);
        let rest = &text[count..];
        let rest = rest
            .strip_prefix(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest);
        return (char::from_u32(number), rest);
    }
    match text.chars().next() {
        Some('\n') => (None, &text[1..]),
        Some(c) => (Some(c), &text[c.len_utf8()..]),
        None => (None, text),
    }
}

/// Reads text in quotes. `text` starts with the quote.
pub fn quoted(text: &str) -> (String, &str) {
    let mut result = String::new();
    let quote = text.chars().next().unwrap_or('"');
    let mut rest = text.get(1..).unwrap_or("");
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if c == quote {
            return (result, after);
        }
        if c == '\\' {
            let (escaped, after) = escape(after);
            result.extend(escaped);
            rest = after;
            continue;
        }
        result.push(c);
        rest = after;
    }
    (result, "")
}

/// Reads a number at the start of a text, such as "-1.5e3".
pub fn number(text: &str) -> Option<(f32, &str)> {
    let bytes = text.as_bytes();
    let mut place = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        place += 1;
    }
    let digits = |mut place: usize| {
        while bytes.get(place).is_some_and(u8::is_ascii_digit) {
            place += 1;
        }
        place
    };
    let start = place;
    place = digits(place);
    let mut count = place - start;
    if bytes.get(place) == Some(&b'.') && bytes.get(place + 1).is_some_and(u8::is_ascii_digit) {
        let end = digits(place + 1);
        count += end - place - 1;
        place = end;
    }
    if count == 0 {
        return None;
    }
    if matches!(bytes.get(place), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(place + 1), Some(b'+' | b'-')));
        let end = digits(place + 1 + sign);
        if end > place + 1 + sign {
            place = end;
        }
    }
    let number: f32 = text[..place].parse().ok()?;
    let number = number.clamp(-1e9, 1e9);
    Some((number, &text[place..]))
}

/// The unit with a name, and how many of it one of these is.
fn unit(name: &str) -> (Unit, f32) {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "px" => (Unit::Px, 1.0),
        "em" => (Unit::Em, 1.0),
        "rem" => (Unit::Rem, 1.0),
        "ex" | "cap" => (Unit::Ex, 1.0),
        "ch" | "ic" => (Unit::Ch, 1.0),
        "lh" | "rlh" => (Unit::Lh, 1.0),
        "pt" => (Unit::Px, 96.0 / 72.0),
        "pc" => (Unit::Px, 16.0),
        "in" => (Unit::Px, 96.0),
        "cm" => (Unit::Px, 96.0 / 2.54),
        "mm" => (Unit::Px, 96.0 / 25.4),
        "q" => (Unit::Px, 96.0 / 101.6),
        "vw" | "svw" | "lvw" | "dvw" | "vi" | "cqw" | "cqi" => (Unit::Vw, 1.0),
        "vh" | "svh" | "lvh" | "dvh" | "vb" | "cqh" | "cqb" => (Unit::Vh, 1.0),
        "vmin" | "svmin" | "dvmin" | "cqmin" => (Unit::Vmin, 1.0),
        "vmax" | "svmax" | "dvmax" | "cqmax" => (Unit::Vmax, 1.0),
        "fr" => (Unit::Fr, 1.0),
        "deg" => (Unit::Deg, 1.0),
        "turn" => (Unit::Deg, 360.0),
        "rad" => (Unit::Deg, 57.295_78),
        "grad" => (Unit::Deg, 0.9),
        "s" => (Unit::Second, 1.0),
        "ms" => (Unit::Second, 0.001),
        _ => (Unit::Other, 1.0),
    }
}

/// Takes a value apart. Spaces and comments are left out.
pub fn tokens(text: &str) -> Vec<Token> {
    let mut rest = text;
    read(&mut rest, None, 0)
}

/// Reads until the bracket that ends this, or until the end.
fn read(rest: &mut &str, end: Option<char>, depth: usize) -> Vec<Token> {
    let mut result = Vec::new();
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if Some(c) == end {
            *rest = after;
            return result;
        }
        if c.is_ascii_whitespace() {
            *rest = after;
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            *rest = comment.split_once("*/").map_or("", |(_, after)| after);
            continue;
        }
        if c == '"' || c == '\'' {
            let (text, after) = quoted(rest);
            result.push(Token::Text(text.into()));
            *rest = after;
            continue;
        }
        if c == '#' && after.starts_with(is_name) {
            let (name, after) = name(after);
            result.push(Token::Hash(name.into()));
            *rest = after;
            continue;
        }
        if let Some((number, after)) = number(rest) {
            *rest = after;
            if let Some(after) = after.strip_prefix('%') {
                result.push(Token::Percent(number));
                *rest = after;
            } else if after.starts_with(|c: char| c.is_ascii_alphabetic()) {
                let (name, after) = name(after);
                let (unit, factor) = unit(&name);
                result.push(Token::Size(number * factor, unit));
                *rest = after;
            } else {
                result.push(Token::Number(number));
            }
            continue;
        }
        let is_name = is_name_start(c) && !(c == '-' && !after.starts_with(is_name_start));
        if is_name {
            let (word, after) = name(rest);
            *rest = after;
            let Some(inside) = after.strip_prefix('(') else {
                result.push(Token::Word(word.into()));
                continue;
            };
            let word = word.to_ascii_lowercase();
            *rest = inside;
            if word == "url" && !inside.trim_ascii_start().starts_with(['"', '\'']) {
                let (address, after) = inside.split_once(')').unwrap_or((inside, ""));
                result.push(Token::Url(address.trim_ascii().into()));
                *rest = after;
                continue;
            }
            if depth >= DEEPEST {
                *rest = "";
                return result;
            }
            let content = read(rest, Some(')'), depth + 1);
            match content.as_slice() {
                [Token::Text(address), ..] if word == "url" => {
                    result.push(Token::Url(address.clone()));
                }
                _ => result.push(Token::Function(word.into(), content)),
            }
            continue;
        }
        *rest = after;
        let end = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            _ => {
                result.push(Token::Mark(c));
                continue;
            }
        };
        if depth >= DEEPEST {
            *rest = "";
            return result;
        }
        let content = read(rest, Some(end), depth + 1);
        result.push(Token::Block(c, content));
    }
    result
}
