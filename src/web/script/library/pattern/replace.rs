//! What texts do with patterns: replace, split and find.

use super::run::{NOWHERE, find};
use super::{Kind, Program};
use crate::script::library::texts;
use crate::script::names::words;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Key, Value};
use crate::script::run::{Basic, Engine};
use alloc::string::String;
use alloc::vec::Vec;

/// A place where something was found.
struct Match {
    slots: Vec<usize>,
}

impl Engine {
    pub(super) fn install_replacing(&mut self) {
        let prototype = self.basic(Basic::String);
        self.methods(
            prototype,
            &[
                ("match", 1, match_text),
                ("matchAll", 1, match_all),
                ("replace", 2, replace_first),
                ("replaceAll", 2, replace_all),
                ("search", 1, search),
                ("split", 2, split),
            ],
        );
    }

    /// Lets objects of scripts that act like patterns do it themselves.
    fn other_way(&mut self, call: Call, name: &str) -> Fallible<Option<Value>> {
        let pattern = call.get(self, 0);
        let Value::Object(id) = pattern else {
            return Ok(None);
        };
        // Patterns only do it themselves with an "exec" of their own.
        let exec = Key::Name(self.names.add_str("exec"));
        if matches!(self.kind(pattern), Kind::Pattern(_)) && self.own(id, exec).is_none() {
            return Ok(None);
        }
        let number = crate::script::run::values::symbols::NAMES;
        let number = number.iter().position(|known| *known == name).unwrap_or(0);
        let key = Key::Symbol(crate::script::run::values::SymbolId(number as u32));
        let Some(method) = self.method(pattern, key)? else {
            return Ok(None);
        };
        let text = self.this_text(call)?;
        let second = call.get(self, 1);
        self.call(method, pattern, &[Value::Text(text), second])
            .map(Some)
    }

    /// Every place of a pattern, or only the first one.
    fn all_matches(&mut self, pattern: Value, text: &[u16], is_all: bool) -> Fallible<Vec<Match>> {
        let (program, _) = self.pattern(pattern)?;
        let flags = program.flags;
        let mut from = 0;
        if flags.is_sticky && !flags.is_global {
            let last = self.get_name(pattern, words::LAST_INDEX)?;
            from = self.to_whole(last)?.max(0.0) as usize;
        }
        let mut all = Vec::new();
        while from <= text.len()
            && let Some(slots) = find(&program, text, from, flags.is_sticky)
        {
            from = slots[1] + usize::from(slots[1] == slots[0]);
            all.push(Match { slots });
            if !is_all {
                break;
            }
        }
        if flags.is_global || flags.is_sticky {
            let last = if flags.is_global {
                0
            } else {
                all.last().map_or(0, |found| found.slots[1])
            };
            self.set_name(pattern, words::LAST_INDEX, Value::count(last))?;
        }
        Ok(all)
    }

    fn replace(&mut self, call: Call, is_all: bool) -> Fallible {
        if let Some(result) = self.other_way(call, "replace")? {
            return Ok(result);
        }
        let this = self.this_text(call)?;
        let text = self.letters(this);
        let pattern = call.get(self, 0);
        let mut with = call.get(self, 1);
        let is_function = self.is_function(with);
        let mut program = None;
        let matches = if let Kind::Pattern(known) = self.kind(pattern) {
            let known = known.program.clone();
            let is_global = known.flags.is_global;
            if is_all && !is_global {
                return self.type_error("replaceAll must be called with a global RegExp");
            }
            program = Some(known);
            self.all_matches(pattern, &text, is_global)?
        } else {
            let wanted = self.to_text(pattern)?;
            let wanted = self.letters(wanted);
            let mut matches = Vec::new();
            let mut from = 0;
            while let Some(at) = texts::find(&text, &wanted, from) {
                let end = at + wanted.len();
                matches.push(Match {
                    slots: Vec::from([at, end]),
                });
                from = end + usize::from(wanted.is_empty());
                if !is_all {
                    break;
                }
            }
            matches
        };
        if !is_function {
            with = Value::Text(self.to_text(with)?);
        }
        if matches.is_empty() {
            return Ok(Value::Text(this));
        }
        let mut out = Vec::with_capacity(text.len());
        let mut done = 0;
        for Match { slots } in matches {
            out.extend_from_slice(&text[done..slots[0]]);
            done = slots[1];
            if is_function {
                let mut given = Vec::new();
                for place in slots.chunks(2) {
                    given.push(if place[0] == NOWHERE || place[1] == NOWHERE {
                        Value::Undefined
                    } else {
                        self.units(text[place[0]..place[1]].to_vec())
                    });
                }
                let groups = match &program {
                    Some(program) => self.groups(program, &given),
                    None => Value::Undefined,
                };
                given.push(Value::count(slots[0]));
                given.push(Value::Text(this));
                if !matches!(groups, Value::Undefined) {
                    given.push(groups);
                }
                let new = self.call(with, Value::Undefined, &given)?;
                let new = self.to_text(new)?;
                out.extend_from_slice(&self.letters(new));
            } else if let Value::Text(with) = with {
                let with = self.letters(with);
                expand(&with, &text, &slots, program.as_deref(), &mut out);
            }
        }
        out.extend_from_slice(&text[done..]);
        Ok(self.units(out))
    }
}

/// Puts groups where "$1" and the like are.
fn expand(
    with: &[u16],
    text: &[u16],
    slots: &[usize],
    program: Option<&Program>,
    out: &mut Vec<u16>,
) {
    let mut at = 0;
    let group = |number: usize| -> Option<&[u16]> {
        let (&start, &end) = (slots.get(number * 2)?, slots.get(number * 2 + 1)?);
        Some(text.get(start..end).unwrap_or(&[]))
    };
    while at < with.len() {
        let unit = with[at];
        let next = with.get(at + 1).copied().unwrap_or(0);
        at += 1;
        if unit != 36 {
            out.push(unit);
            continue;
        }
        match next {
            36 => out.push(36),
            38 => out.extend_from_slice(&text[slots[0]..slots[1]]),
            96 => out.extend_from_slice(&text[..slots[0]]),
            39 => out.extend_from_slice(&text[slots[1]..]),
            48..=57 => {
                let first = usize::from(next - 48);
                let second = with.get(at + 1).filter(|unit| (48..=57).contains(*unit));
                let both = second.map(|&unit| first * 10 + usize::from(unit - 48));
                if let Some(found) = both.filter(|&n| n > 0).and_then(group) {
                    out.extend_from_slice(found);
                    at += 1;
                } else if let Some(found) = Some(first).filter(|&n| n > 0).and_then(group) {
                    out.extend_from_slice(found);
                } else {
                    out.extend([36, next]);
                }
            }
            60 if program.is_some_and(|program| !program.names.is_empty()) => {
                let end = with[at..].iter().position(|&unit| unit == 62);
                if let (Some(end), Some(program)) = (end, program) {
                    let name = String::from_utf16_lossy(&with[at + 1..at + end]);
                    for (known, number) in &program.names {
                        if *known == name {
                            out.extend_from_slice(group(*number as usize).unwrap_or(&[]));
                        }
                    }
                    at += end;
                } else {
                    out.extend([36, 60]);
                }
            }
            _ => {
                out.push(36);
                continue;
            }
        }
        at += 1;
    }
}

fn replace_first(engine: &mut Engine, call: Call) -> Fallible {
    engine.replace(call, false)
}

fn replace_all(engine: &mut Engine, call: Call) -> Fallible {
    engine.replace(call, true)
}

/// Makes a pattern out of anything else.
fn as_pattern(engine: &mut Engine, value: Value, flags: &str) -> Fallible {
    if matches!(engine.kind(value), Kind::Pattern(_)) {
        return Ok(value);
    }
    let source = match value {
        Value::Undefined => engine.text("(?:)"),
        value => value,
    };
    let flags = engine.text(flags);
    engine.new_pattern(source, flags)
}

fn match_text(engine: &mut Engine, call: Call) -> Fallible {
    if let Some(result) = engine.other_way(call, "match")? {
        return Ok(result);
    }
    let this = engine.this_text(call)?;
    let text = engine.letters(this);
    let pattern = as_pattern(engine, call.get(engine, 0), "")?;
    let (program, _) = engine.pattern(pattern)?;
    if !program.flags.is_global {
        return Ok(match engine.search(pattern, &text)? {
            Some(slots) => engine.match_object(&program, Value::Text(this), &slots),
            None => Value::Null,
        });
    }
    let matches = engine.all_matches(pattern, &text, true)?;
    if matches.is_empty() {
        return Ok(Value::Null);
    }
    let matches = matches.into_iter();
    let parts = matches.map(|found| engine.units(text[found.slots[0]..found.slots[1]].to_vec()));
    let parts = parts.collect();
    Ok(engine.list(parts))
}

fn match_all(engine: &mut Engine, call: Call) -> Fallible {
    let this = engine.this_text(call)?;
    let text = engine.letters(this);
    let pattern = as_pattern(engine, call.get(engine, 0), "g")?;
    let (program, _) = engine.pattern(pattern)?;
    if !program.flags.is_global {
        return engine.type_error("matchAll must be called with a global RegExp");
    }
    let matches = engine.all_matches(pattern, &text, true)?;
    let matches = matches.into_iter();
    let all = matches.map(|found| engine.match_object(&program, Value::Text(this), &found.slots));
    let all = all.collect();
    let all = engine.list(all);
    Ok(engine.new_cursor(all, crate::script::run::objects::What::Values))
}

fn search(engine: &mut Engine, call: Call) -> Fallible {
    let this = engine.this_text(call)?;
    let text = engine.letters(this);
    let pattern = as_pattern(engine, call.get(engine, 0), "")?;
    let (program, _) = engine.pattern(pattern)?;
    let found = find(&program, &text, 0, program.flags.is_sticky);
    Ok(found.map_or(Value::Int(-1), |slots| Value::count(slots[0])))
}

fn split(engine: &mut Engine, call: Call) -> Fallible {
    if let Some(result) = engine.other_way(call, "split")? {
        return Ok(result);
    }
    let this = engine.this_text(call)?;
    let text = engine.letters(this);
    let by = call.get(engine, 0);
    let most = match call.get(engine, 1) {
        Value::Undefined => usize::MAX,
        most => engine.to_bits(most)? as u32 as usize,
    };
    let mut parts = Vec::new();
    if matches!(by, Value::Undefined) {
        parts.push(Value::Text(this));
    } else if let Kind::Pattern(pattern) = engine.kind(by) {
        let program = pattern.program.clone();
        if text.is_empty() {
            if find(&program, &text, 0, true).is_none() {
                parts.push(Value::Text(this));
            }
            return Ok(engine.list(parts));
        }
        let (mut start, mut from) = (0, 0);
        while from < text.len()
            && parts.len() < most
            && let Some(slots) = find(&program, &text, from, false)
        {
            let (at, end) = (slots[0], slots[1]);
            if at >= text.len() {
                break;
            }
            if end == start {
                from = at + 1;
                continue;
            }
            parts.push(engine.units(text[start..at].to_vec()));
            for place in slots[2..].chunks(2) {
                parts.push(if place[0] == NOWHERE {
                    Value::Undefined
                } else {
                    engine.units(text[place[0]..place[1]].to_vec())
                });
            }
            start = end;
            from = if end == at { at + 1 } else { end };
        }
        parts.push(engine.units(text[start..].to_vec()));
    } else {
        let by = engine.to_text(by)?;
        let by = engine.letters(by);
        if by.is_empty() {
            for &unit in text.iter().take(most) {
                parts.push(engine.units(Vec::from([unit])));
            }
            return Ok(engine.list(parts));
        }
        let mut start = 0;
        while let Some(at) = texts::find(&text, &by, start) {
            if parts.len() >= most {
                break;
            }
            parts.push(engine.units(text[start..at].to_vec()));
            start = at + by.len();
        }
        parts.push(engine.units(text[start..].to_vec()));
    }
    parts.truncate(most);
    Ok(engine.list(parts))
}
