//! Takes HTML apart into text and tags. Pages are full of mistakes, so nothing
//! here ever fails.

use alloc::borrow::Cow;
use alloc::string::String;

pub enum Token<'a> {
    Text(&'a str),
    Open(Tag<'a>),
    /// The name of a tag that ends.
    Close(&'a str),
    Comment(&'a str),
}

pub struct Tag<'a> {
    pub name: &'a str,
    /// Everything after the name.
    rest: &'a str,
}

/// Goes through the attributes of a tag. Values still have names for characters.
pub struct Attributes<'a>(&'a str);

impl<'a> Iterator for Attributes<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let rest = self
            .0
            .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        // The first character is part of the name, even if it is a "=".
        let first = rest.chars().next()?;
        let found =
            rest[first.len_utf8()..].find(|c: char| c.is_ascii_whitespace() || "=/".contains(c));
        let end = found.map_or(rest.len(), |end| end + first.len_utf8());
        let (name, after) = rest.split_at(end);
        let mut value = "";
        let mut rest = after.trim_ascii_start();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_ascii_start();
            let quote = after.chars().next().filter(|c| "\"'".contains(*c));
            (value, rest) = match quote {
                Some(quote) => after[1..].split_once(quote).unwrap_or((&after[1..], "")),
                None => {
                    let end = after.find(|c: char| c.is_ascii_whitespace());
                    after.split_at(end.unwrap_or(after.len()))
                }
            };
        }
        self.0 = rest;
        Some((name, value))
    }
}

impl<'a> Tag<'a> {
    pub fn attributes(&self) -> Attributes<'a> {
        Attributes(self.rest)
    }

    /// Drawings close tags like this. Everywhere else it means nothing.
    pub fn ends_itself(&self) -> bool {
        self.rest.ends_with('/')
    }
}

pub struct Tokens<'a> {
    rest: &'a str,
    /// Everything until the end of this one is text, whatever it looks like.
    raw: Option<&'a str>,
}

impl<'a> Tokens<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            rest: text,
            raw: None,
        }
    }

    fn take(&mut self, count: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(count);
        self.rest = rest;
        taken
    }
}

/// These have no tags in them.
pub const RAW: [&str; 9] = [
    "script", "style", "textarea", "title", "iframe", "xmp", "noembed", "noframes", "noscript",
];

/// The place where a tag ends. A ">" in quotes does not count.
fn end_of_tag(text: &str) -> usize {
    let mut quote = None;
    let mut before = 0;
    for (place, byte) in text.bytes().enumerate() {
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'>' => return place,
            // Only after "=", because some pages have single ones in between.
            None if matches!(byte, b'"' | b'\'') && before == b'=' => quote = Some(byte),
            None => {}
        }
        if !byte.is_ascii_whitespace() {
            before = byte;
        }
    }
    text.len()
}

fn find_end(text: &str, name: &str) -> usize {
    let mut place = 0;
    while let Some(found) = text[place..].find("</") {
        place += found;
        let after = text.as_bytes().get(place + 2..place + 2 + name.len());
        if after.is_some_and(|after| after.eq_ignore_ascii_case(name.as_bytes())) {
            return place;
        }
        place += 2;
    }
    text.len()
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        if let Some(name) = self.raw.take() {
            let end = find_end(self.rest, name);
            if end > 0 {
                return Some(Token::Text(self.take(end)));
            }
        }
        loop {
            if self.rest.is_empty() {
                return None;
            }
            let Some(after) = self.rest.strip_prefix('<') else {
                let end = self.rest.find('<').unwrap_or(self.rest.len());
                return Some(Token::Text(self.take(end)));
            };
            if let Some(comment) = after.strip_prefix("!--") {
                let end = comment.find("-->");
                let whole = end.map_or(comment.len(), |end| end + 3);
                self.take(4 + whole);
                return Some(Token::Comment(&comment[..end.unwrap_or(comment.len())]));
            }
            let is_end = after.starts_with('/');
            let content = after.strip_prefix('/').unwrap_or(after);
            if after.starts_with(['!', '?']) {
                let end = after.find('>');
                let whole = end.map_or(after.len(), |end| end + 1);
                self.take(1 + whole);
                let content = &after[..end.unwrap_or(after.len())];
                let kind = content.get(1..8);
                if kind.is_some_and(|kind| kind.eq_ignore_ascii_case("doctype")) {
                    continue;
                }
                // Some scripts mark places with these.
                return Some(Token::Comment(content.strip_prefix('!').unwrap_or(content)));
            }
            if !content.starts_with(|c: char| c.is_ascii_alphabetic()) {
                // Only a "<" in the text.
                let end = after.find('<').unwrap_or(after.len());
                return Some(Token::Text(self.take(1 + end)));
            }
            let end = end_of_tag(content);
            let tag = &content[..end];
            let used = self.rest.len() - content.len() + end;
            self.take((used + 1).min(self.rest.len()));
            let split = tag.find(|c: char| c.is_ascii_whitespace() || c == '/');
            let (name, rest) = tag.split_at(split.unwrap_or(tag.len()));
            if is_end {
                return Some(Token::Close(name));
            }
            if RAW.iter().any(|raw| raw.eq_ignore_ascii_case(name)) {
                self.raw = Some(name);
            }
            return Some(Token::Open(Tag { name, rest }));
        }
    }
}

/// Names for characters, as in "&copy;".
const NAMES: [(&str, char); 110] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{A0}'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("hellip", '…'),
    ("mdash", '—'),
    ("ndash", '–'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("sbquo", '‚'),
    ("bdquo", '„'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("bull", '•'),
    ("middot", '·'),
    ("times", '×'),
    ("divide", '÷'),
    ("minus", '−'),
    ("plusmn", '±'),
    ("deg", '°'),
    ("micro", 'µ'),
    ("para", '¶'),
    ("sect", '§'),
    ("euro", '€'),
    ("pound", '£'),
    ("yen", '¥'),
    ("cent", '¢'),
    ("frac12", '½'),
    ("frac14", '¼'),
    ("frac34", '¾'),
    ("sup2", '²'),
    ("sup3", '³'),
    ("larr", '←'),
    ("rarr", '→'),
    ("uarr", '↑'),
    ("darr", '↓'),
    ("auml", 'ä'),
    ("ouml", 'ö'),
    ("uuml", 'ü'),
    ("Auml", 'Ä'),
    ("Ouml", 'Ö'),
    ("Uuml", 'Ü'),
    ("szlig", 'ß'),
    ("eacute", 'é'),
    ("egrave", 'è'),
    ("ecirc", 'ê'),
    ("agrave", 'à'),
    ("aacute", 'á'),
    ("acirc", 'â'),
    ("ccedil", 'ç'),
    ("iacute", 'í'),
    ("oacute", 'ó'),
    ("uacute", 'ú'),
    ("ntilde", 'ñ'),
    ("ocirc", 'ô'),
    ("icirc", 'î'),
    ("ucirc", 'û'),
    ("aring", 'å'),
    ("aelig", 'æ'),
    ("oslash", 'ø'),
    ("ensp", ' '),
    ("emsp", ' '),
    ("thinsp", ' '),
    ("zwnj", '\u{200C}'),
    ("shy", '\u{AD}'),
    ("check", '✓'),
    ("cross", '✗'),
    ("star", '☆'),
    ("starf", '★'),
    ("hearts", '♥'),
    ("spades", '♠'),
    ("clubs", '♣'),
    ("diams", '♦'),
    ("infin", '∞'),
    ("ne", '≠'),
    ("le", '≤'),
    ("ge", '≥'),
    ("asymp", '≈'),
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("pi", 'π'),
    ("sigma", 'σ'),
    ("omega", 'ω'),
    ("mu", 'μ'),
    ("lambda", 'λ'),
    ("Delta", 'Δ'),
    ("Omega", 'Ω'),
    ("harr", '↔'),
    ("rArr", '⇒'),
    ("dagger", '†'),
    ("Dagger", '‡'),
    ("permil", '‰'),
    ("sup1", '¹'),
    ("iexcl", '¡'),
    ("iquest", '¿'),
    ("ordm", 'º'),
    ("ordf", 'ª'),
    ("Eacute", 'É'),
    ("rsaquor", '›'),
];

/// Turns names and numbers of characters into characters.
pub fn decode(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut result = String::with_capacity(text.len());
    let mut parts = text.split('&');
    result.push_str(parts.next().unwrap_or(""));
    for part in parts {
        let end = part.find(|c: char| !c.is_ascii_alphanumeric() && c != '#');
        let (name, rest) = part.split_at(end.unwrap_or(part.len()));
        let Some(character) = character(name) else {
            result.push('&');
            result.push_str(part);
            continue;
        };
        result.push(character);
        result.push_str(rest.strip_prefix(';').unwrap_or(rest));
    }
    Cow::Owned(result)
}

fn character(name: &str) -> Option<char> {
    let Some(number) = name.strip_prefix('#') else {
        let found = NAMES.iter().find(|(known, _)| *known == name);
        return found.map(|&(_, character)| character);
    };
    let number = match number.strip_prefix(['x', 'X']) {
        Some(digits) => u32::from_str_radix(digits, 16).ok()?,
        None => number.parse().ok()?,
    };
    // Many pages mean the characters of Windows with these.
    if let 0x80..=0x9F = number {
        return Some(from_windows(number as u8));
    }
    char::from_u32(number).filter(|&c| c != '\0')
}

/// The characters that Windows has where Latin-1 has none.
const WINDOWS: [char; 32] = [
    '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
];

fn from_windows(byte: u8) -> char {
    match byte {
        0x80..=0x9F => WINDOWS[usize::from(byte - 0x80)],
        _ => byte.into(),
    }
}

/// Reads the text of a page. `kind` is what the server says about it.
pub fn to_text(data: &[u8], kind: &str) -> String {
    let start = &data[..data.len().min(2048)];
    let start = String::from_utf8_lossy(start).to_ascii_lowercase();
    let names = ["iso-8859-1", "windows-1252", "latin1"];
    let is_old = |text: &str| names.iter().any(|name| text.contains(name));
    if is_old(kind) || !kind.contains("charset") && start.contains("charset") && is_old(&start) {
        return data.iter().map(|&byte| from_windows(byte)).collect();
    }
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    String::from_utf8_lossy(data).into_owned()
}
