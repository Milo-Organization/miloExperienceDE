//! "RegExp": patterns that texts can fit to.

mod read;
mod replace;
mod run;
mod sets;

use crate::script::names::{Name, words};
use crate::script::run::objects::{Call, Kind, WRITABLE};
use crate::script::run::values::{Fallible, Id, Key, Value};
use crate::script::run::{Basic, Engine};
use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
pub use read::Program;
use run::NOWHERE;

/// What the letters behind a pattern change.
#[derive(Clone, Copy, Default, Debug)]
pub struct Flags {
    pub has_places: bool,
    pub is_global: bool,
    pub ignores_case: bool,
    /// Every line has a start and an end.
    pub is_many: bool,
    /// "." also fits to the end of a line.
    pub has_lines: bool,
    pub has_points: bool,
    pub has_sets: bool,
    pub is_sticky: bool,
}

impl Flags {
    fn read(letters: &str) -> Option<Self> {
        let mut flags = Self::default();
        for letter in letters.chars() {
            let flag = match letter {
                'd' => &mut flags.has_places,
                'g' => &mut flags.is_global,
                'i' => &mut flags.ignores_case,
                'm' => &mut flags.is_many,
                's' => &mut flags.has_lines,
                'u' => &mut flags.has_points,
                'v' => &mut flags.has_sets,
                'y' => &mut flags.is_sticky,
                _ => return None,
            };
            if core::mem::replace(flag, true) {
                return None;
            }
        }
        Some(flags)
    }

    fn letters(self) -> String {
        let all = [
            (self.has_places, 'd'),
            (self.is_global, 'g'),
            (self.ignores_case, 'i'),
            (self.is_many, 'm'),
            (self.has_lines, 's'),
            (self.has_points, 'u'),
            (self.has_sets, 'v'),
            (self.is_sticky, 'y'),
        ];
        let on = all.into_iter().filter(|(is_on, _)| *is_on);
        on.map(|(_, letter)| letter).collect()
    }

    /// Do two units that belong together count as one character?
    pub fn is_unicode(self) -> bool {
        self.has_points || self.has_sets
    }
}

pub struct Pattern {
    pub program: Rc<Program>,
    pub source: Name,
}

impl Engine {
    pub(super) fn install_patterns(&mut self) {
        let prototype = self.basic(Basic::RegExp);
        self.class("RegExp", 2, new, Basic::RegExp);
        self.methods(
            prototype,
            &[
                ("exec", 1, exec),
                ("test", 1, test),
                ("toString", 0, pattern_text),
                ("compile", 2, compile),
            ],
        );
        for (name, function) in [
            ("flags", flags as super::NativeFunction),
            ("source", source),
            ("global", is_global),
            ("ignoreCase", ignores_case),
            ("multiline", is_many),
            ("dotAll", has_lines),
            ("unicode", has_points),
            ("unicodeSets", has_sets),
            ("sticky", is_sticky),
            ("hasIndices", has_places),
        ] {
            let key = self.str_key(name);
            self.getter(prototype, key, name, function);
        }
        self.install_replacing();
    }

    /// Makes a pattern. The same text only gets read once.
    pub fn new_pattern(&mut self, source: Value, flags: Value) -> Fallible {
        let prototype = self.basic(Basic::RegExp);
        self.pattern_for(source, flags, prototype)
    }

    fn pattern_for(&mut self, source: Value, letters: Value, prototype: Id) -> Fallible {
        let (source, letters) = (self.to_text(source)?, self.to_text(letters)?);
        let source = self.letters(source);
        let source = self.names.add(&source);
        let letters = String::from_utf16_lossy(&self.letters(letters));
        let letters_name = self.names.add_str(&letters);
        let program = match self.programs.get(&(source, letters_name)) {
            Some(program) => program.clone(),
            None => {
                let Some(flags) = Flags::read(&letters) else {
                    let text = format!("Invalid flags supplied to RegExp constructor '{letters}'");
                    return self.fail(Basic::SyntaxError, &text);
                };
                match read::read(self.names.text(source), flags) {
                    Ok(program) => {
                        let program = Rc::new(program);
                        self.programs
                            .insert((source, letters_name), program.clone());
                        program
                    }
                    Err(problem) => {
                        let text = String::from_utf16_lossy(self.names.text(source));
                        let text = format!("Invalid regular expression: /{text}/: {problem}");
                        return self.fail(Basic::SyntaxError, &text);
                    }
                }
            }
        };
        let kind = Kind::Pattern(Box::new(Pattern { program, source }));
        let id = self.new_object(kind, prototype);
        let key = Key::Name(words::LAST_INDEX);
        self.object_mut(id).table.add(key, Value::Int(0), WRITABLE);
        Ok(Value::Object(id))
    }

    pub fn pattern(&mut self, value: Value) -> Fallible<(Rc<Program>, Name)> {
        if let Kind::Pattern(pattern) = self.kind(value) {
            return Ok((pattern.program.clone(), pattern.source));
        }
        self.type_error("RegExp method called on incompatible receiver")
    }

    /// Looks for a pattern from where it stopped before, if it is one of those.
    fn search(&mut self, pattern: Value, text: &Arc<[u16]>) -> Fallible<Option<Vec<usize>>> {
        let (program, _) = self.pattern(pattern)?;
        let flags = program.flags;
        if !flags.is_global && !flags.is_sticky {
            return Ok(run::find(&program, text, 0, false));
        }
        let from = self.get_name(pattern, words::LAST_INDEX)?;
        let from = self.to_whole(from)?.max(0.0) as usize;
        let found = if from > text.len() {
            None
        } else {
            run::find(&program, text, from, flags.is_sticky)
        };
        let end = found.as_ref().map_or(0, |found| found[1]);
        self.set_name(pattern, words::LAST_INDEX, Value::count(end))?;
        Ok(found)
    }

    /// The object that "exec" returns.
    fn match_object(&mut self, program: &Program, text: Value, slots: &[usize]) -> Value {
        let letters = match text {
            Value::Text(text) => self.letters(text),
            _ => return Value::Null,
        };
        let mut items = Vec::new();
        for place in slots.chunks(2) {
            items.push(if place[0] == NOWHERE || place[1] == NOWHERE {
                Value::Undefined
            } else {
                self.units(letters[place[0]..place[1]].to_vec())
            });
        }
        let groups = self.groups(program, &items);
        let list = self.list(items);
        let Value::Object(id) = list else {
            return list;
        };
        self.put_name(id, words::INDEX, Value::count(slots[0]));
        self.put_name(id, words::INPUT, text);
        self.put_name(id, words::GROUPS, groups);
        if program.flags.has_places {
            let mut places = Vec::new();
            for place in slots.chunks(2) {
                places.push(if place[0] == NOWHERE {
                    Value::Undefined
                } else {
                    let pair = place.iter().map(|&at| Value::count(at)).collect();
                    self.list(pair)
                });
            }
            let groups = self.groups(program, &places);
            let places = self.list(places);
            if let Value::Object(places) = places {
                self.put_name(places, words::GROUPS, groups);
            }
            self.put_name(id, words::INDICES, places);
        }
        list
    }

    fn groups(&mut self, program: &Program, items: &[Value]) -> Value {
        if program.names.is_empty() {
            return Value::Undefined;
        }
        let groups = self.plain();
        self.object_mut(groups).prototype = None;
        for (name, number) in &program.names {
            let value = items[*number as usize];
            let key = self.str_key(name);
            if !matches!(value, Value::Undefined) || self.own(groups, key).is_none() {
                self.put(groups, key, value);
            }
        }
        Value::Object(groups)
    }
}

fn new(engine: &mut Engine, call: Call) -> Fallible {
    let (mut source, mut letters) = (call.get(engine, 0), call.get(engine, 1));
    if let Kind::Pattern(pattern) = engine.kind(source) {
        if !call.is_new() && matches!(letters, Value::Undefined) {
            return Ok(source);
        }
        let (name, flags) = (pattern.source, pattern.program.flags);
        source = engine.name_text(name);
        if matches!(letters, Value::Undefined) {
            letters = engine.text(&flags.letters());
        }
    }
    if matches!(source, Value::Undefined) {
        source = engine.text("(?:)");
    }
    if matches!(letters, Value::Undefined) {
        letters = engine.text("");
    }
    let prototype = engine.prototype_for(call.new_target, Basic::RegExp)?;
    engine.pattern_for(source, letters, prototype)
}

/// An old way to change a pattern.
fn compile(engine: &mut Engine, call: Call) -> Fallible {
    let letters = match call.get(engine, 1) {
        Value::Undefined => engine.text(""),
        letters => letters,
    };
    let new = engine.new_pattern(call.get(engine, 0), letters)?;
    if let (Value::Object(new), Value::Object(id)) = (new, call.this) {
        let kind = core::mem::replace(&mut engine.object_mut(new).kind, Kind::Plain);
        engine.object_mut(id).kind = kind;
    }
    Ok(call.this)
}

fn exec(engine: &mut Engine, call: Call) -> Fallible {
    let (program, _) = engine.pattern(call.this)?;
    let text = engine.to_text(call.get(engine, 0))?;
    let letters = engine.letters(text);
    Ok(match engine.search(call.this, &letters)? {
        Some(slots) => engine.match_object(&program, Value::Text(text), &slots),
        None => Value::Null,
    })
}

fn test(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_text(call.get(engine, 0))?;
    let letters = engine.letters(text);
    let found = engine.search(call.this, &letters)?;
    Ok(Value::Bool(found.is_some()))
}

/// The pattern as it has to be written between two "/".
fn source_text(engine: &Engine, source: Name) -> String {
    let source = String::from_utf16_lossy(engine.names.text(source));
    if source.is_empty() {
        return "(?:)".into();
    }
    let mut text = String::new();
    let mut is_escaped = false;
    let mut is_in_set = false;
    for c in source.chars() {
        match c {
            '/' if !is_escaped && !is_in_set => text.push('\\'),
            '\n' => {
                text.push_str("\\n");
                continue;
            }
            '[' if !is_escaped => is_in_set = true,
            ']' if !is_escaped => is_in_set = false,
            _ => {}
        }
        is_escaped = c == '\\' && !is_escaped;
        text.push(c);
    }
    text
}

fn pattern_text(engine: &mut Engine, call: Call) -> Fallible {
    let (program, source) = engine.pattern(call.this)?;
    let source = source_text(engine, source);
    Ok(engine.text(&format!("/{source}/{}", program.flags.letters())))
}

fn source(engine: &mut Engine, call: Call) -> Fallible {
    let text = match engine.kind(call.this) {
        Kind::Pattern(pattern) => source_text(engine, pattern.source),
        _ => "(?:)".into(),
    };
    Ok(engine.text(&text))
}

fn flags(engine: &mut Engine, call: Call) -> Fallible {
    let letters = match engine.kind(call.this) {
        Kind::Pattern(pattern) => pattern.program.flags.letters(),
        _ => String::new(),
    };
    Ok(engine.text(&letters))
}

fn flag(engine: &Engine, call: Call, get: impl Fn(Flags) -> bool) -> Fallible {
    Ok(match engine.kind(call.this) {
        Kind::Pattern(pattern) => Value::Bool(get(pattern.program.flags)),
        _ => Value::Undefined,
    })
}

fn is_global(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.is_global)
}

fn ignores_case(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.ignores_case)
}

fn is_many(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.is_many)
}

fn has_lines(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.has_lines)
}

fn has_points(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.has_points)
}

fn has_sets(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.has_sets)
}

fn is_sticky(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.is_sticky)
}

fn has_places(engine: &mut Engine, call: Call) -> Fallible {
    flag(engine, call, |flags| flags.has_places)
}
