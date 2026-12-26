//! Reads style sheets: rules, and the groups that they are in.

use super::media::Condition;
use super::names::Property;
use super::select::{self, Selector};
use super::token::{Token, tokens};
use crate::pages::address::Address;
use crate::pages::tree::{Atom, atom};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::ops::Range;

/// Groups of groups that are deeper than this do not get read.
const DEEPEST: usize = 24;

/// One line of a rule, such as "color: red".
#[derive(Clone, Debug)]
pub struct Line {
    pub property: Property,
    pub value: Arc<[Token]>,
    pub is_important: bool,
    /// It uses values with a name.
    pub has_names: bool,
}

pub struct Rule {
    pub selectors: Arc<[Selector]>,
    /// All of these have to be true.
    pub conditions: Arc<[Condition]>,
    /// A place in the layers of the sheet.
    pub layer: Option<usize>,
    /// Where its lines are in the text.
    parts: Vec<Range<usize>>,
    lines: OnceCell<Vec<Line>>,
}

/// Another sheet that this one wants.
pub struct Import {
    pub address: String,
    pub condition: Condition,
    pub layer: Option<Box<str>>,
}

#[derive(Default)]
pub struct Sheet {
    text: String,
    pub rules: Vec<Rule>,
    /// The names of all layers in the order in which they come first.
    pub layers: Vec<Box<str>>,
    pub imports: Vec<Import>,
    /// How something looks at the end of a movement.
    pub ends: Vec<(Atom, Vec<Line>)>,
    /// Where it comes from, for the addresses in it.
    address: Option<Address>,
}

/// What is around a rule.
#[derive(Clone)]
struct Around {
    conditions: Arc<[Condition]>,
    layer: Option<usize>,
    selectors: Option<Arc<[Selector]>>,
    depth: usize,
}

impl Sheet {
    pub fn read(text: &str, address: Option<&Address>) -> Self {
        let mut sheet = Self {
            text: without_comments(text),
            address: address.cloned(),
            ..Self::default()
        };
        let text = core::mem::take(&mut sheet.text);
        let around = Around {
            conditions: Arc::new([]),
            layer: None,
            selectors: None,
            depth: 0,
        };
        sheet.block(&text, 0..text.len(), &around);
        sheet.text = text;
        sheet
    }

    pub fn address(&self) -> Option<&Address> {
        self.address.as_ref()
    }

    /// Makes everything depend on one more condition.
    pub fn only_if(&mut self, condition: &Condition) {
        for rule in &mut self.rules {
            let known = rule.conditions.iter().cloned();
            rule.conditions = known.chain([condition.clone()]).collect();
        }
    }

    pub fn only_for(&mut self, media: &str) {
        self.only_if(&Condition::media(media));
    }

    /// The lines of a rule. They only get read when something needs them.
    pub fn lines<'a>(&'a self, rule: &'a Rule) -> &'a [Line] {
        rule.lines.get_or_init(|| {
            let mut result = Vec::new();
            for part in &rule.parts {
                result.extend(lines(&self.text[part.clone()], self.address.as_ref()));
            }
            result
        })
    }

    fn layer(&mut self, around: &Around, name: &str) -> usize {
        let name = match around.layer {
            Some(layer) => format!("{}.{name}", self.layers[layer]),
            None => name.to_string(),
        };
        let known = self.layers.iter().position(|layer| **layer == name);
        known.unwrap_or_else(|| {
            self.layers.push(name.into());
            self.layers.len() - 1
        })
    }

    /// Reads everything in a pair of brackets, or the whole sheet.
    fn block(&mut self, text: &str, range: Range<usize>, around: &Around) {
        let mut place = range.start;
        // The lines between other rules.
        let mut parts = Vec::new();
        // This one comes before the rules in it.
        let own = around.selectors.is_some().then(|| {
            self.rules.push(Rule {
                selectors: around.selectors.clone().unwrap_or_default(),
                conditions: around.conditions.clone(),
                layer: around.layer,
                parts: Vec::new(),
                lines: OnceCell::new(),
            });
            self.rules.len() - 1
        });
        while place < range.end {
            let start = place;
            let rest = &text[start..range.end];
            let found = next_mark(rest, |c| matches!(c, ';' | '{' | '}'));
            let end = start + found;
            let head = text[start..end].trim_ascii();
            let is_named = head.starts_with("--");
            if !text[end..range.end].starts_with('{') || is_named {
                // Values with a name can have brackets in them.
                let end = if is_named {
                    start + end_of_value(rest)
                } else {
                    end
                };
                if let Some(rule) = head.strip_prefix('@') {
                    self.statement(rule, around);
                } else if !head.is_empty() {
                    parts.push(start..end);
                }
                place = end + 1;
                continue;
            }
            let inside = end + 1;
            let length = next_mark_deep(&text[inside..range.end]);
            let content = inside..inside + length;
            place = content.end + 1;
            if around.depth >= DEEPEST {
                continue;
            }
            if let Some(rule) = head.strip_prefix('@') {
                self.group(text, rule, content, around);
                continue;
            }
            let selectors = select::read(head, around.selectors.as_deref());
            if let Some(selectors) = selectors.filter(|selectors| !selectors.is_empty()) {
                let around = Around {
                    selectors: Some(selectors.into()),
                    depth: around.depth + 1,
                    ..around.clone()
                };
                self.block(text, content, &around);
            }
        }
        if let Some(own) = own {
            self.rules[own].parts = parts;
        }
    }

    /// A rule that starts with an "@" and has nothing in brackets.
    fn statement(&mut self, rule: &str, around: &Around) {
        let (name, rest) = split_word(rule);
        match name {
            "import" => {
                let all = tokens(rest);
                let Some(Token::Text(address) | Token::Url(address)) = all.first() else {
                    return;
                };
                let layer = all.iter().find_map(|token| match token {
                    Token::Word(word) if &**word == "layer" => Some(format!("import {address}")),
                    Token::Function(name, content) if &**name == "layer" => {
                        let parts = content.iter().map(|token| match token {
                            Token::Word(word) => word.to_string(),
                            _ => ".".to_string(),
                        });
                        Some(parts.collect())
                    }
                    _ => None,
                });
                // What is left after the address and the layer are conditions.
                let mut conditions = rest;
                if let Some(end) = rest.find(['"', '\'', ')']) {
                    let quote = &rest[end..=end];
                    conditions = &rest[end + 1..];
                    if quote != ")" {
                        conditions = conditions.split_once(quote).map_or("", |(_, after)| after);
                    }
                }
                let mut conditions = conditions.trim_start_matches([')', ' ']);
                if let Some(after) = conditions.strip_prefix("layer") {
                    conditions = match after.strip_prefix('(') {
                        Some(after) => after.split_once(')').map_or("", |(_, after)| after),
                        None => after,
                    };
                }
                self.imports.push(Import {
                    address: address.to_string(),
                    condition: Condition::media(conditions),
                    layer: layer.map(String::into_boxed_str),
                });
            }
            "layer" => {
                for name in rest.split(',') {
                    self.layer(around, name.trim_ascii());
                }
            }
            _ => {}
        }
    }

    /// A rule that starts with an "@" and has other rules in it.
    fn group(&mut self, text: &str, rule: &str, content: Range<usize>, around: &Around) {
        let (name, rest) = split_word(rule);
        let mut around = around.clone();
        around.depth += 1;
        match name {
            "media" | "supports" => {
                let condition = if name == "media" {
                    Condition::media(rest)
                } else {
                    Condition::supports(rest)
                };
                let conditions = around.conditions.iter().cloned();
                around.conditions = conditions.chain([condition]).collect();
            }
            "layer" => {
                let name = rest.trim_ascii();
                let own = format!("@{}", self.layers.len());
                let name = if name.is_empty() { &own } else { name };
                around.layer = Some(self.layer(&around, name));
            }
            // Everything on a page is in its scope.
            "scope" | "starting-style" if name == "scope" => {}
            _ if name.ends_with("keyframes") => {
                self.movement(text, rest.trim_ascii(), content);
                return;
            }
            _ => return,
        }
        self.block(text, content, &around);
    }

    fn movement(&mut self, text: &str, name: &str, content: Range<usize>) {
        let name = name.trim_matches(['"', '\'']);
        let mut rest = &text[content];
        while let Some((when, after)) = rest.split_once('{') {
            let length = next_mark_deep(after);
            let is_end = when
                .split(',')
                .any(|when| matches!(when.trim_ascii(), "to" | "100%"));
            if is_end {
                let lines = lines(&after[..length], self.address.as_ref());
                self.ends.push((atom(name), lines));
            }
            rest = after.get(length + 1..).unwrap_or("");
        }
    }
}

fn split_word(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
    text.split_at(end.unwrap_or(text.len()))
}

/// Reads the lines in a rule or in an attribute.
pub fn lines(text: &str, address: Option<&Address>) -> Vec<Line> {
    let mut result = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = end_of_value(rest);
        let line = &rest[..end];
        rest = rest.get(end + 1..).unwrap_or("");
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim_ascii();
        // The names that rules make up can have large letters.
        let property = if name.starts_with("--") {
            Property::find(name)
        } else {
            Property::find(&name.to_ascii_lowercase())
        };
        let Some(property) = property else {
            continue;
        };
        let mut value = value.trim_ascii();
        let mut is_important = false;
        if let Some((before, last)) = value.rsplit_once('!')
            && last.trim_ascii().eq_ignore_ascii_case("important")
        {
            (value, is_important) = (before, true);
        }
        let mut value = tokens(value);
        if let Some(address) = address {
            place_addresses(&mut value, address);
        }
        if value.is_empty() && !matches!(property, Property::Named(_)) {
            continue;
        }
        result.push(Line {
            property,
            has_names: has_names(&value),
            value: value.into(),
            is_important,
        });
    }
    result
}

pub fn has_names(tokens: &[Token]) -> bool {
    tokens.iter().any(|token| match token {
        Token::Function(name, content) => matches!(&**name, "var" | "env") || has_names(content),
        Token::Block(_, content) => has_names(content),
        _ => false,
    })
}

/// Makes whole addresses out of those that count from the sheet.
fn place_addresses(tokens: &mut [Token], address: &Address) {
    for token in tokens {
        match token {
            Token::Url(url) if !url.starts_with("data:") && !url.starts_with('#') => {
                if let Some(whole) = address.join(url) {
                    *url = whole.to_string().into();
                }
            }
            Token::Function(name, content) => {
                if name.ends_with("image-set") {
                    for token in &mut *content {
                        if let Token::Text(text) = token {
                            *token = Token::Url(text.clone());
                        }
                    }
                }
                place_addresses(content, address);
            }
            Token::Block(_, content) => place_addresses(content, address),
            _ => {}
        }
    }
}

/// Goes over a text, and tells `stop` about every character that is not in
/// quotes. Returns the place where that says to stop.
fn walk(text: &str, mut stop: impl FnMut(u8) -> bool) -> usize {
    let bytes = text.as_bytes();
    let mut place = 0;
    while place < bytes.len() {
        match bytes[place] {
            b'\\' => place += 1,
            quote @ (b'"' | b'\'') => {
                place += 1;
                while place < bytes.len() && bytes[place] != quote {
                    if bytes[place] == b'\n' {
                        // Someone forgot to end it.
                        break;
                    }
                    place += if bytes[place] == b'\\' { 2 } else { 1 };
                }
            }
            byte => {
                if stop(byte) {
                    return place;
                }
            }
        }
        place += 1;
    }
    bytes.len()
}

/// Where one of the wanted characters is that is not in brackets like "(".
fn next_mark(text: &str, is_wanted: impl Fn(char) -> bool) -> usize {
    let mut depth = 0;
    walk(text, |byte| {
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            // A bracket that nobody has closed must not take in the whole sheet.
            b'{' | b'}' => return true,
            _ => {}
        }
        depth <= 0 && is_wanted(char::from(byte))
    })
}

/// Where the "}" is that ends this.
fn next_mark_deep(text: &str) -> usize {
    let mut depth = 0;
    walk(text, |byte| {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        depth < 0
    })
}

/// Where the next ";" is that is not in any brackets.
pub fn end_of_value(text: &str) -> usize {
    let mut depth = 0;
    walk(text, |byte| {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        byte == b';' && depth <= 0
    })
}

fn without_comments(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let mut last = 0;
        let found = walk(rest, |byte| {
            let is_comment = last == b'/' && byte == b'*';
            last = byte;
            is_comment
        });
        // An address without quotes can have a "/*" in it, too.
        if found >= rest.len() {
            result.push_str(rest);
            return result;
        }
        result.push_str(&rest[..found - 1]);
        result.push(' ');
        rest = rest[found + 1..]
            .split_once("*/")
            .map_or("", |(_, after)| after);
        if rest.is_empty() {
            return result;
        }
    }
}
