//! Cuts the text of a script into words, numbers, texts and signs.

use crate::script::names::{Name, Names};
use alloc::string::String;
use alloc::vec::Vec;

/// Why a script makes no sense, and where in its text.
#[derive(Debug)]
pub struct Problem {
    pub text: String,
    pub place: usize,
}

/// A sign such as "=>", with its characters in one number.
pub type Sign = u32;

pub const fn sign(text: &str) -> Sign {
    let bytes = text.as_bytes();
    let mut sign = 0;
    let mut place = 0;
    while place < bytes.len() {
        sign = sign << 8 | bytes[place] as u32;
        place += 1;
    }
    sign
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Token {
    End,
    /// Words of the language are names too. `true` if it is written with "\u".
    Name(Name, bool),
    /// A name that starts with "#".
    Private(Name),
    Number(f64),
    Text(Name),
    Sign(Sign),
}

/// Goes through the text. The token that it is at is in `token`.
#[derive(Clone, Copy)]
pub struct Place {
    pub token: Token,
    /// Where the token starts and ends.
    pub start: usize,
    pub end: usize,
    /// Is it on another line than the one before?
    pub is_new_line: bool,
    /// Where the token before ended.
    pub last_end: usize,
}

pub struct Tokens<'a> {
    pub text: &'a str,
    pub names: Names,
    pub now: Place,
}

pub fn is_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$' || (!c.is_ascii() && c.is_alphabetic())
}

pub fn is_part(c: char) -> bool {
    is_start(c)
        || c.is_ascii_digit()
        || (!c.is_ascii() && c.is_alphanumeric())
        || matches!(c, '\u{200C}' | '\u{200D}' | '\u{300}'..='\u{36F}')
}

pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{B}'
            | '\u{C}'
            | ' '
            | '\u{A0}'
            | '\u{FEFF}'
            | '\n'
            | '\r'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

type Result<T> = core::result::Result<T, Problem>;

impl<'a> Tokens<'a> {
    pub fn new(text: &'a str, names: Names) -> Self {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        Self {
            text,
            names,
            now: Place {
                token: Token::End,
                start: 0,
                end: 0,
                is_new_line: true,
                last_end: 0,
            },
        }
    }

    pub fn problem(&self, text: &str) -> Problem {
        Problem {
            text: text.into(),
            place: self.now.start,
        }
    }

    fn byte(&self, place: usize) -> u8 {
        self.text.as_bytes().get(place).copied().unwrap_or(0)
    }

    fn character(&self, place: usize) -> Option<char> {
        self.text.get(place..)?.chars().next()
    }

    /// Goes over spaces and remarks. Returns whether a line ended.
    fn skip_space(&mut self, place: &mut usize) -> Result<bool> {
        let mut is_new_line = *place == 0;
        loop {
            match self.byte(*place) {
                b' ' | b'\t' | 0xB | 0xC => *place += 1,
                b'\n' | b'\r' => {
                    is_new_line = true;
                    *place += 1;
                }
                b'/' if self.byte(*place + 1) == b'/' => self.skip_line(place),
                b'#' if *place == 0 && self.byte(1) == b'!' => self.skip_line(place),
                b'/' if self.byte(*place + 1) == b'*' => {
                    let rest = &self.text[*place + 2..];
                    let Some(length) = rest.find("*/") else {
                        return Err(self.problem("a remark never ends"));
                    };
                    is_new_line |= rest[..length].contains(['\n', '\r', '\u{2028}']);
                    *place += length + 4;
                }
                // Old pages hide their scripts from even older browsers.
                b'<' if self.text[*place..].starts_with("<!--") => self.skip_line(place),
                b'-' if is_new_line && self.text[*place..].starts_with("-->") => {
                    self.skip_line(place);
                }
                byte if byte >= 0x80 => match self.character(*place) {
                    Some(c) if is_space(c) => {
                        is_new_line |= matches!(c, '\u{2028}' | '\u{2029}');
                        *place += c.len_utf8();
                    }
                    _ => return Ok(is_new_line),
                },
                _ => return Ok(is_new_line),
            }
        }
    }

    fn skip_line(&self, place: &mut usize) {
        let rest = &self.text[*place..];
        let length = rest.find(['\n', '\r', '\u{2028}', '\u{2029}']);
        *place += length.unwrap_or(rest.len());
    }

    /// Goes to the next token.
    pub fn next(&mut self) -> Result<()> {
        let mut place = self.now.end;
        self.now.last_end = place;
        self.now.is_new_line = self.skip_space(&mut place)?;
        self.now.start = place;
        let byte = self.byte(place);
        self.now.token = match byte {
            0 if place >= self.text.len() => Token::End,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' | b'\\' | 0x80.. => {
                let (name, is_escaped) = self.read_name(&mut place, false)?;
                Token::Name(name, is_escaped)
            }
            b'#' => {
                place += 1;
                Token::Private(self.read_name(&mut place, true)?.0)
            }
            b'0'..=b'9' => self.read_number(&mut place)?,
            b'.' if self.byte(place + 1).is_ascii_digit() => self.read_number(&mut place)?,
            b'"' | b'\'' => self.read_text(&mut place, byte)?,
            _ => self.read_sign(&mut place)?,
        };
        self.now.end = place;
        Ok(())
    }

    fn read_name(&mut self, place: &mut usize, is_private: bool) -> Result<(Name, bool)> {
        let start = *place;
        while matches!(self.byte(*place), b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' | b'0'..=b'9') {
            *place += 1;
        }
        let byte = self.byte(*place);
        let is_plain = byte != b'\\' && byte < 0x80;
        if is_plain && !is_private {
            return Ok((self.names.add_str(&self.text[start..*place]), false));
        }
        // This one keeps scripts from getting at private things by their names.
        let mut name = String::from(if is_private { "\0#" } else { "" });
        name.push_str(&self.text[start..*place]);
        let mut is_escaped = false;
        loop {
            match self.character(*place) {
                Some('\\') if self.byte(*place + 1) == b'u' => {
                    *place += 2;
                    let c = self.read_code(place).and_then(char::from_u32);
                    let Some(c) = c.filter(|&c| is_part(c)) else {
                        return Err(self.problem("this name makes no sense"));
                    };
                    name.push(c);
                    is_escaped = true;
                }
                Some(c) if is_part(c) => {
                    name.push(c);
                    *place += c.len_utf8();
                }
                _ => break,
            }
        }
        if *place == start {
            return Err(self.problem("this character makes no sense here"));
        }
        Ok((self.names.add_str(&name), is_escaped))
    }

    /// Reads what comes after "\u".
    fn read_code(&self, place: &mut usize) -> Option<u32> {
        if self.byte(*place) == b'{' {
            let rest = &self.text[*place + 1..];
            let length = rest.find('}')?;
            *place += length + 2;
            return u32::from_str_radix(&rest[..length], 16).ok();
        }
        self.read_digits(place, 4)
    }

    fn read_digits(&self, place: &mut usize, count: usize) -> Option<u32> {
        let digits = self.text.get(*place..*place + count)?;
        let is_good = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        *place += count;
        u32::from_str_radix(digits, 16).ok().filter(|_| is_good)
    }

    fn read_number(&mut self, place: &mut usize) -> Result<Token> {
        let start = *place;
        let radix = match (self.byte(start), self.byte(start + 1) | 0x20) {
            (b'0', b'x') => 16,
            (b'0', b'o') => 8,
            (b'0', b'b') => 2,
            _ => 10,
        };
        let value = if radix != 10 {
            *place += 2;
            let mut value = 0.0;
            loop {
                let byte = self.byte(*place);
                match char::from(byte).to_digit(radix) {
                    Some(digit) => value = value * f64::from(radix) + f64::from(digit),
                    None if byte == b'_' => {}
                    None => break,
                }
                *place += 1;
            }
            value
        } else {
            let digits = |place: &mut usize| {
                while matches!(self.byte(*place), b'0'..=b'9' | b'_') {
                    *place += 1;
                }
            };
            digits(place);
            let whole = &self.text[start..*place];
            // An old way to write numbers with 8 digits.
            let is_old = whole.len() > 1
                && whole.starts_with('0')
                && whole.bytes().all(|b| (b'0'..b'8').contains(&b));
            if is_old {
                let value = whole
                    .bytes()
                    .fold(0.0, |sum, digit| sum * 8.0 + f64::from(digit - b'0'));
                return Ok(Token::Number(value));
            }
            if self.byte(*place) == b'.' {
                *place += 1;
                digits(place);
            }
            if self.byte(*place) | 0x20 == b'e' {
                let sign = usize::from(matches!(self.byte(*place + 1), b'+' | b'-'));
                if self.byte(*place + 1 + sign).is_ascii_digit() {
                    *place += 1 + sign;
                    digits(place);
                }
            }
            let text = &self.text[start..*place];
            let value = if text.contains('_') {
                text.replace('_', "").parse()
            } else {
                text.parse()
            };
            value.map_err(|_| self.problem("this number makes no sense"))?
        };
        if self.byte(*place) == b'n' {
            *place += 1;
        }
        if self.character(*place).is_some_and(is_start) {
            return Err(self.problem("this number makes no sense"));
        }
        Ok(Token::Number(value))
    }

    fn read_text(&mut self, place: &mut usize, quote: u8) -> Result<Token> {
        *place += 1;
        let start = *place;
        loop {
            match self.byte(*place) {
                byte if byte == quote => {
                    let name = self.names.add_str(&self.text[start..*place]);
                    *place += 1;
                    return Ok(Token::Text(name));
                }
                b'\\' => break,
                b'\n' | b'\r' => return Err(self.problem("a text never ends")),
                0 if *place >= self.text.len() => return Err(self.problem("a text never ends")),
                _ => *place += 1,
            }
        }
        let mut units: Vec<u16> = self.text[start..*place].encode_utf16().collect();
        loop {
            match self.character(*place) {
                None | Some('\n' | '\r') => return Err(self.problem("a text never ends")),
                Some('\\') => {
                    if !self.read_escape(place, &mut units) {
                        return Err(self.problem("this text makes no sense"));
                    }
                }
                Some(c) => {
                    *place += c.len_utf8();
                    if c == char::from(quote) {
                        return Ok(Token::Text(self.names.add(&units)));
                    }
                    units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
                }
            }
        }
    }

    /// Reads something that starts with "\". Returns whether it makes sense.
    fn read_escape(&self, place: &mut usize, units: &mut Vec<u16>) -> bool {
        *place += 1;
        let Some(c) = self.character(*place) else {
            return false;
        };
        *place += c.len_utf8();
        let c = match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{C}',
            'v' => '\u{B}',
            '\r' => {
                if self.byte(*place) == b'\n' {
                    *place += 1;
                }
                return true;
            }
            '\n' | '\u{2028}' | '\u{2029}' => return true,
            'x' | 'u' => {
                let code = if c == 'x' {
                    self.read_digits(place, 2)
                } else {
                    self.read_code(place)
                };
                match code {
                    Some(code @ ..=0xFFFF) => units.push(code as u16),
                    Some(code @ ..=0x10_FFFF) => {
                        let code = code - 0x1_0000;
                        units.push(0xD800 | (code >> 10) as u16);
                        units.push(0xDC00 | (code & 0x3FF) as u16);
                    }
                    _ => return false,
                }
                return true;
            }
            '0'..='7' => {
                let mut code = u32::from(c) - 48;
                let most = if c <= '3' { 2 } else { 1 };
                for _ in 0..most {
                    let digit @ b'0'..=b'7' = self.byte(*place) else {
                        break;
                    };
                    code = code * 8 + u32::from(digit) - 48;
                    *place += 1;
                }
                units.push(code as u16);
                return true;
            }
            c => c,
        };
        units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        true
    }

    fn read_sign(&mut self, place: &mut usize) -> Result<Token> {
        const LONG: [&str; 33] = [
            ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>",
            "==", "!=", "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=",
            "%=", "&=", "|=", "^=", "<<", ">>", "**",
        ];
        let rest = &self.text[*place..];
        let byte = self.byte(*place);
        let next = self.byte(*place + 1);
        let has_more = matches!(
            next,
            b'=' | b'>' | b'<' | b'&' | b'|' | b'?' | b'.' | b'+' | b'-' | b'*'
        );
        if has_more {
            for long in LONG {
                if rest.starts_with(long) {
                    // "a?.5:1" is a question with a number.
                    if long == "?." && self.byte(*place + 2).is_ascii_digit() {
                        break;
                    }
                    *place += long.len();
                    return Ok(Token::Sign(sign(long)));
                }
            }
        }
        if !b"{}()[];,<>+-*/%&|^!~?:=.@`".contains(&byte) {
            return Err(self.problem("this character makes no sense here"));
        }
        *place += 1;
        Ok(Token::Sign(u32::from(byte)))
    }

    /// Reads a pattern for texts, while the token is the "/" at its start. Returns
    /// it and the letters behind it.
    pub fn read_pattern(&mut self) -> Result<(Name, Name)> {
        let start = self.now.start + 1;
        let mut place = start;
        let mut is_in_class = false;
        loop {
            match self.character(place) {
                None | Some('\n' | '\r') => return Err(self.problem("a pattern never ends")),
                Some('\\') => {
                    place += 1;
                    place += self.character(place).map_or(0, char::len_utf8);
                    continue;
                }
                Some('[') => is_in_class = true,
                Some(']') => is_in_class = false,
                Some('/') if !is_in_class => break,
                _ => {}
            }
            place += self.character(place).map_or(1, char::len_utf8);
        }
        let pattern = self.names.add_str(&self.text[start..place]);
        place += 1;
        let start = place;
        while self.byte(place).is_ascii_alphabetic() {
            place += 1;
        }
        let flags = self.names.add_str(&self.text[start..place]);
        self.now.end = place;
        self.next()?;
        Ok((pattern, flags))
    }

    /// Reads a part of a template, from after the "`" or "}" up to the next "${" or
    /// "`". Returns the text (if it makes sense), how it is written, and whether
    /// this was the last part.
    pub fn read_template(&mut self) -> Result<(Option<Name>, Name, bool)> {
        let mut place = self.now.start + 1;
        let mut units = Vec::new();
        let mut raw = Vec::new();
        let mut is_good = true;
        let is_last = loop {
            match self.character(place) {
                None => return Err(self.problem("a template never ends")),
                Some('`') => {
                    place += 1;
                    break true;
                }
                Some('$') if self.byte(place + 1) == b'{' => {
                    place += 2;
                    break false;
                }
                Some('\\') => {
                    let start = place;
                    is_good &= self.read_escape(&mut place, &mut units);
                    raw.extend(self.text[start..place].encode_utf16());
                }
                Some('\r') => {
                    place += 1;
                    if self.byte(place) != b'\n' {
                        units.push(10);
                        raw.push(10);
                    }
                }
                Some(c) => {
                    place += c.len_utf8();
                    let mut both = [0; 2];
                    let both = c.encode_utf16(&mut both);
                    units.extend_from_slice(both);
                    raw.extend_from_slice(both);
                }
            }
        };
        self.now.end = place;
        let text = is_good.then(|| self.names.add(&units));
        let raw = self.names.add(&raw);
        self.next()?;
        Ok((text, raw, is_last))
    }
}
