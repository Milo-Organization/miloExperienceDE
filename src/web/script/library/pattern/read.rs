//! Reads a pattern and turns it into steps for `run`.

use super::Flags;
use super::sets::{LAST, Set, class, property};
use crate::script::library::texts::point;
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// One character, or one of many.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum One {
    Char(u32),
    /// Big and small letters are the same.
    Fold(u32),
    /// Everything but the end of a line.
    Any,
    All,
    Set(u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    /// `true` reads backwards.
    One(One, bool),
    /// The same thing many times.
    Run {
        one: One,
        least: u32,
        most: u32,
        is_greedy: bool,
    },
    /// Tries the next step first, and this one if that fails.
    Try(u32),
    /// The other way round.
    TryLater(u32),
    Jump(u32),
    Save(u32),
    /// Forgets groups, from one to another.
    Forget(u32, u32),
    Start,
    End,
    /// Between a word and something else, or not.
    Edge(bool),
    /// The same text as a group has.
    Again(u32, bool),
    /// Looks ahead or behind. What it looks for is next, up to a place.
    Look {
        end: u32,
        is_not: bool,
    },
    Found,
    SetCount(u32),
    /// Decides whether a loop goes on. Its body is next.
    Loop {
        count: u32,
        least: u32,
        most: u32,
        is_greedy: bool,
        end: u32,
    },
    /// Goes back to the start of a loop.
    Next(u32, u32),
}

#[derive(Debug)]
pub struct Program {
    pub steps: Vec<Step>,
    pub sets: Vec<Set>,
    /// How many groups there are, with the whole text as the first one.
    pub groups: u32,
    /// All places that it remembers: two for each group, and two for each loop.
    pub slots: u32,
    pub names: Vec<(String, u32)>,
    pub flags: Flags,
}

enum Node {
    Empty,
    One(One),
    Start,
    End,
    Edge(bool),
    Group(Box<Node>, u32),
    Again(u32),
    Named(String),
    Look(Box<Node>, bool, bool),
    Repeat {
        inner: Box<Node>,
        least: u32,
        most: u32,
        is_greedy: bool,
        groups: (u32, u32),
    },
    All(Vec<Node>),
    Either(Vec<Node>),
}

struct Reader<'a> {
    text: &'a [u16],
    at: usize,
    sets: Vec<Set>,
    groups: u32,
    names: Vec<(String, u32)>,
    flags: Flags,
    depth: usize,
    /// How many groups the whole pattern has.
    all: u32,
}

type Result<T> = core::result::Result<T, String>;

pub fn read(text: &[u16], flags: Flags) -> Result<Program> {
    let mut reader = Reader {
        text,
        at: 0,
        sets: Vec::new(),
        groups: 1,
        names: Vec::new(),
        flags,
        depth: 0,
        all: count_groups(text),
    };
    let node = reader.either()?;
    if reader.at < text.len() {
        return Err("Unmatched ')'".into());
    }
    let mut writer = Writer {
        steps: Vec::new(),
        slots: reader.groups * 2,
        names: &reader.names,
    };
    writer.write(&node, false)?;
    writer.steps.push(Step::Found);
    Ok(Program {
        slots: writer.slots,
        steps: writer.steps,
        sets: reader.sets,
        groups: reader.groups,
        names: reader.names,
        flags,
    })
}

fn count_groups(text: &[u16]) -> u32 {
    let mut count = 0;
    let mut is_in_set = false;
    let mut at = 0;
    while at < text.len() {
        match text[at] {
            92 => at += 1,
            91 => is_in_set = true,
            93 => is_in_set = false,
            40 if !is_in_set => {
                let is_plain = text.get(at + 1) != Some(&63);
                let is_named =
                    text.get(at + 2) == Some(&60) && !matches!(text.get(at + 3), Some(33 | 61));
                count += u32::from(is_plain || is_named);
            }
            _ => {}
        }
        at += 1;
    }
    count
}

pub fn fold(c: u32) -> u32 {
    if c < 128 {
        return u32::from((c as u8).to_ascii_lowercase());
    }
    let Some(c) = char::from_u32(c) else {
        return c;
    };
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) => u32::from(lower),
        _ => u32::from(c),
    }
}

impl Reader<'_> {
    fn now(&self) -> Option<char> {
        let &unit = self.text.get(self.at)?;
        Some(char::from_u32(u32::from(unit)).unwrap_or('\u{FFFD}'))
    }

    fn eat(&mut self, c: char) -> bool {
        let is_here = self.now() == Some(c);
        self.at += usize::from(is_here);
        is_here
    }

    fn eat_all(&mut self, text: &str) -> bool {
        let units: Vec<u16> = text.encode_utf16().collect();
        let is_here = self.text[self.at..].starts_with(&units);
        if is_here {
            self.at += units.len();
        }
        is_here
    }

    /// The next character. Two units can belong together if the pattern says so.
    fn character(&mut self) -> Option<u32> {
        if self.at >= self.text.len() {
            return None;
        }
        let (c, size) = if self.flags.is_unicode() {
            point(self.text, self.at)
        } else {
            (u32::from(self.text[self.at]), 1)
        };
        self.at += size;
        Some(c)
    }

    fn either(&mut self) -> Result<Node> {
        self.depth += 1;
        if self.depth > 200 {
            return Err("too many groups in each other".into());
        }
        let mut ways = Vec::from([self.all()?]);
        while self.eat('|') {
            ways.push(self.all()?);
        }
        self.depth -= 1;
        Ok(if ways.len() == 1 {
            ways.swap_remove(0)
        } else {
            Node::Either(ways)
        })
    }

    fn all(&mut self) -> Result<Node> {
        let mut parts = Vec::new();
        while !matches!(self.now(), None | Some('|' | ')')) {
            let before = self.groups;
            let part = self.part()?;
            parts.push(self.repeat(part, before)?);
        }
        Ok(if parts.len() == 1 {
            parts.swap_remove(0)
        } else {
            Node::All(parts)
        })
    }

    fn repeat(&mut self, part: Node, before: u32) -> Result<Node> {
        let (least, most) = match self.now() {
            Some('*') => (0, u32::MAX),
            Some('+') => (1, u32::MAX),
            Some('?') => (0, 1),
            Some('{') => match self.counts() {
                Some(counts) => counts,
                None => return Ok(part),
            },
            _ => return Ok(part),
        };
        self.at += 1;
        if least > most {
            return Err("numbers out of order in {} quantifier".into());
        }
        let is_greedy = !self.eat('?');
        if matches!(part, Node::Start | Node::End | Node::Edge(_)) {
            return Err("Nothing to repeat".into());
        }
        Ok(Node::Repeat {
            inner: Box::new(part),
            least,
            most,
            is_greedy,
            groups: (before, self.groups),
        })
    }

    /// Reads "{1,2}" and stays at its end. Anything else is only text.
    fn counts(&mut self) -> Option<(u32, u32)> {
        let start = self.at;
        self.at += 1;
        let least = self.number();
        let most = if self.eat(',') {
            if self.now() == Some('}') {
                Some(u32::MAX)
            } else {
                self.number()
            }
        } else {
            least
        };
        match (least, most, self.now()) {
            (Some(least), Some(most), Some('}')) => Some((least, most)),
            _ => {
                self.at = start;
                None
            }
        }
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        let mut number: u32 = 0;
        while let Some(digit) = self.now().and_then(|c| c.to_digit(10)) {
            number = number.saturating_mul(10).saturating_add(digit);
            self.at += 1;
        }
        (self.at > start).then_some(number.min(u32::MAX - 1))
    }

    fn single(&self, c: u32) -> Node {
        Node::One(if self.flags.ignores_case {
            One::Fold(fold(c))
        } else {
            One::Char(c)
        })
    }

    fn set(&mut self, mut set: Set) -> Node {
        set.finish();
        if self.flags.ignores_case {
            set.add_cases();
        }
        self.sets.push(set);
        Node::One(One::Set(self.sets.len() as u32 - 1))
    }

    fn part(&mut self) -> Result<Node> {
        let Some(c) = self.now() else {
            return Ok(Node::Empty);
        };
        match c {
            '^' => {
                self.at += 1;
                Ok(Node::Start)
            }
            '$' => {
                self.at += 1;
                Ok(Node::End)
            }
            '.' => {
                self.at += 1;
                let has_lines = self.flags.has_lines;
                Ok(Node::One(if has_lines { One::All } else { One::Any }))
            }
            '(' => {
                self.at += 1;
                self.group()
            }
            '[' => {
                self.at += 1;
                let set = self.read_set()?;
                Ok(self.set(set))
            }
            '\\' => {
                self.at += 1;
                self.escape()
            }
            '*' | '+' | '?' => Err("Nothing to repeat".into()),
            '{' if self.flags.is_unicode() => Err("Lone quantifier brackets".into()),
            _ => {
                let c = self.character().unwrap_or(0);
                Ok(self.single(c))
            }
        }
    }

    fn group(&mut self) -> Result<Node> {
        let mut number = None;
        let mut look = None;
        let flags = self.flags;
        if self.eat_all("?:") {
        } else if self.eat_all("?=") {
            look = Some((false, false));
        } else if self.eat_all("?!") {
            look = Some((false, true));
        } else if self.eat_all("?<=") {
            look = Some((true, false));
        } else if self.eat_all("?<!") {
            look = Some((true, true));
        } else {
            if self.eat_all("?<") {
                let name = self.name()?;
                self.names.push((name, self.groups));
            } else if self.eat('?') {
                self.change_flags()?;
                number = Some(0);
            }
            if number.is_none() {
                number = Some(self.groups);
                self.groups += 1;
            }
        }
        let inner = self.either()?;
        self.flags = flags;
        if !self.eat(')') {
            return Err("Unterminated group".into());
        }
        Ok(match (look, number) {
            (Some((is_behind, is_not)), _) => Node::Look(Box::new(inner), is_behind, is_not),
            (_, Some(number @ 1..)) => Node::Group(Box::new(inner), number),
            _ => inner,
        })
    }

    /// Reads "i-m:", which only counts in this group.
    fn change_flags(&mut self) -> Result<()> {
        let mut is_on = true;
        loop {
            match self.now() {
                Some('-') => is_on = false,
                Some('i') => self.flags.ignores_case = is_on,
                Some('s') => self.flags.has_lines = is_on,
                Some('m') => {}
                Some(':') => {
                    self.at += 1;
                    return Ok(());
                }
                _ => return Err("Invalid group".into()),
            }
            self.at += 1;
        }
    }

    fn name(&mut self) -> Result<String> {
        let start = self.at;
        while !matches!(self.now(), None | Some('>')) {
            self.at += 1;
        }
        let name = String::from_utf16_lossy(&self.text[start..self.at]);
        if name.is_empty() || !self.eat('>') {
            return Err("Invalid capture group name".into());
        }
        Ok(name)
    }

    fn escape(&mut self) -> Result<Node> {
        let Some(c) = self.now() else {
            return Err("\\ at end of pattern".into());
        };
        match c {
            'b' | 'B' => {
                self.at += 1;
                return Ok(Node::Edge(c == 'b'));
            }
            '1'..='9' => {
                let start = self.at;
                let number = self.number().unwrap_or(0);
                if number <= self.all {
                    return Ok(Node::Again(number));
                }
                self.at = start;
            }
            'k' if self.text.get(self.at + 1) == Some(&60) => {
                self.at += 2;
                return self.name().map(Node::Named);
            }
            _ => {}
        }
        if let Some(set) = self.class()? {
            return Ok(self.set(set));
        }
        let c = self.escaped()?;
        Ok(self.single(c))
    }

    /// Reads "d" and the like after a "\".
    fn class(&mut self) -> Result<Option<Set>> {
        let c = self.now().unwrap_or(' ');
        if let Some(set) = class(c) {
            self.at += 1;
            return Ok(Some(set));
        }
        if !matches!(c, 'p' | 'P') || !self.flags.is_unicode() {
            return Ok(None);
        }
        self.at += 1;
        if !self.eat('{') {
            return Err("Invalid property name".into());
        }
        let start = self.at;
        while !matches!(self.now(), None | Some('}')) {
            self.at += 1;
        }
        let name = String::from_utf16_lossy(&self.text[start..self.at]);
        self.at += 1;
        match property(&name) {
            Some(set) if c == 'P' => Ok(Some(set.others())),
            Some(set) => Ok(Some(set)),
            None => Err("Invalid property name".into()),
        }
    }

    fn digits(&mut self, count: usize) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + count)?;
        let mut code = 0;
        for &digit in digits {
            code = code * 16 + char::from_u32(u32::from(digit))?.to_digit(16)?;
        }
        self.at += count;
        Some(code)
    }

    /// The character that is written after a "\".
    fn escaped(&mut self) -> Result<u32> {
        let Some(c) = self.character() else {
            return Err("\\ at end of pattern".into());
        };
        Ok(match char::from_u32(c).unwrap_or(' ') {
            'n' => 10,
            't' => 9,
            'r' => 13,
            'v' => 11,
            'f' => 12,
            'c' => match self.now() {
                Some(letter) if letter.is_ascii_alphabetic() => {
                    self.at += 1;
                    letter as u32 % 32
                }
                _ => {
                    self.at -= 1;
                    92
                }
            },
            'x' => self.digits(2).unwrap_or(c),
            'u' => {
                if self.flags.is_unicode() && self.eat('{') {
                    let mut code: u32 = 0;
                    while let Some(digit) = self.now().and_then(|c| c.to_digit(16)) {
                        code = code.saturating_mul(16).saturating_add(digit);
                        self.at += 1;
                    }
                    if !self.eat('}') || code > LAST {
                        return Err("Invalid Unicode escape".into());
                    }
                    return Ok(code);
                }
                let Some(first) = self.digits(4) else {
                    return Ok(c);
                };
                let is_first = self.flags.is_unicode() && first & 0xFC00 == 0xD800;
                let back = self.at;
                if is_first
                    && self.eat_all("\\u")
                    && let Some(second) = self.digits(4)
                    && second & 0xFC00 == 0xDC00
                {
                    return Ok(((first & 0x3FF) << 10 | second & 0x3FF) + 0x1_0000);
                }
                self.at = back;
                first
            }
            '0'..='7' => {
                let mut code = c - 48;
                while let Some(digit) = self.now().and_then(|c| c.to_digit(8)) {
                    if code * 8 + digit > 255 {
                        break;
                    }
                    code = code * 8 + digit;
                    self.at += 1;
                }
                code
            }
            _ => c,
        })
    }

    /// Reads a set from after its "[".
    fn read_set(&mut self) -> Result<Set> {
        let is_not = self.eat('^');
        let mut set = Set::default();
        loop {
            match self.now() {
                None => return Err("Unterminated character class".into()),
                Some(']') => {
                    self.at += 1;
                    break;
                }
                Some('[') if self.flags.has_sets => {
                    self.at += 1;
                    let inner = self.read_set()?;
                    set.add_all(&inner);
                    continue;
                }
                _ => {}
            }
            if self.flags.has_sets && (self.eat_all("--") || self.eat_all("&&")) {
                let keeps_same = self.text[self.at - 1] == 38;
                let other = if self.eat('[') {
                    self.read_set()?
                } else {
                    let mut other = Set::default();
                    if let Some(one) = self.in_set(&mut other)? {
                        other.add(one, one);
                    }
                    other.finish();
                    other
                };
                set.finish();
                set = set.cut(&other, keeps_same);
                continue;
            }
            let Some(first) = self.in_set(&mut set)? else {
                continue;
            };
            let is_range = self.now() == Some('-') && self.text.get(self.at + 1) != Some(&93);
            if !is_range || (self.flags.has_sets && self.text.get(self.at + 1) == Some(&45)) {
                set.add(first, first);
                continue;
            }
            self.at += 1;
            match self.in_set(&mut set)? {
                Some(last) if last < first => {
                    return Err("Range out of order in character class".into());
                }
                Some(last) => set.add(first, last),
                None => {
                    set.add(first, first);
                    set.add(45, 45);
                }
            }
        }
        if is_not && self.flags.ignores_case {
            set.finish();
            set.add_cases();
        }
        set.finish();
        Ok(if is_not { set.others() } else { set })
    }

    /// One character of a set. Whole classes go right into it.
    fn in_set(&mut self, set: &mut Set) -> Result<Option<u32>> {
        if !self.eat('\\') {
            return Ok(self.character());
        }
        if self.eat('b') {
            return Ok(Some(8));
        }
        if let Some(class) = self.class()? {
            set.add_all(&class);
            return Ok(None);
        }
        self.escaped().map(Some)
    }
}

struct Writer<'a> {
    steps: Vec<Step>,
    slots: u32,
    names: &'a [(String, u32)],
}

impl Writer<'_> {
    fn here(&self) -> u32 {
        self.steps.len() as u32
    }

    fn add(&mut self, step: Step) -> usize {
        self.steps.push(step);
        self.steps.len() - 1
    }

    fn write(&mut self, node: &Node, is_behind: bool) -> Result<()> {
        if self.steps.len() > 200_000 {
            return Err("Regular expression too large".to_string());
        }
        match node {
            Node::Empty => {}
            Node::One(one) => {
                self.add(Step::One(*one, is_behind));
            }
            Node::Start => {
                self.add(Step::Start);
            }
            Node::End => {
                self.add(Step::End);
            }
            Node::Edge(is_edge) => {
                self.add(Step::Edge(*is_edge));
            }
            Node::Group(inner, number) => {
                let (first, second) = (number * 2, number * 2 + 1);
                self.add(Step::Save(if is_behind { second } else { first }));
                self.write(inner, is_behind)?;
                self.add(Step::Save(if is_behind { first } else { second }));
            }
            Node::Again(number) => {
                self.add(Step::Again(*number, is_behind));
            }
            Node::Named(name) => {
                let found = self.names.iter().find(|(known, _)| known == name);
                let Some(&(_, number)) = found else {
                    return Err("Invalid named capture referenced".into());
                };
                self.add(Step::Again(number, is_behind));
            }
            Node::Look(inner, looks_behind, is_not) => {
                let look = self.add(Step::Look {
                    end: 0,
                    is_not: *is_not,
                });
                self.write(inner, *looks_behind)?;
                self.add(Step::Found);
                let here = self.here();
                if let Step::Look { end, .. } = &mut self.steps[look] {
                    *end = here;
                }
            }
            Node::All(parts) => {
                if is_behind {
                    for part in parts.iter().rev() {
                        self.write(part, true)?;
                    }
                } else {
                    for part in parts {
                        self.write(part, false)?;
                    }
                }
            }
            Node::Either(ways) => {
                let mut jumps = Vec::new();
                for (number, way) in ways.iter().enumerate() {
                    if number + 1 == ways.len() {
                        self.write(way, is_behind)?;
                        break;
                    }
                    let start = self.add(Step::Try(0));
                    self.write(way, is_behind)?;
                    jumps.push(self.add(Step::Jump(0)));
                    self.steps[start] = Step::Try(self.here());
                }
                for jump in jumps {
                    self.steps[jump] = Step::Jump(self.here());
                }
            }
            Node::Repeat {
                inner,
                least,
                most,
                is_greedy,
                groups,
            } => self.write_repeat(inner, (*least, *most), *is_greedy, *groups, is_behind)?,
        }
        Ok(())
    }

    fn write_repeat(
        &mut self,
        inner: &Node,
        (least, most): (u32, u32),
        is_greedy: bool,
        groups: (u32, u32),
        is_behind: bool,
    ) -> Result<()> {
        if let (Node::One(one), false) = (inner, is_behind) {
            self.add(Step::Run {
                one: *one,
                least,
                most,
                is_greedy,
            });
            return Ok(());
        }
        if (least, most) == (0, 1) {
            let start = self.add(Step::Jump(0));
            self.write(inner, is_behind)?;
            let here = self.here();
            self.steps[start] = if is_greedy {
                Step::Try(here)
            } else {
                Step::TryLater(here)
            };
            return Ok(());
        }
        let count = self.slots;
        self.slots += 2;
        self.add(Step::SetCount(count));
        let head = self.add(Step::Jump(0));
        if groups.0 < groups.1 {
            self.add(Step::Forget(groups.0, groups.1));
        }
        self.write(inner, is_behind)?;
        self.add(Step::Next(count, head as u32));
        let end = self.here();
        self.steps[head] = Step::Loop {
            count,
            least,
            most,
            is_greedy,
            end,
        };
        Ok(())
    }
}
