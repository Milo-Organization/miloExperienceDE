//! Steps that give things new values.

use super::Builder;
use crate::script::code::Op;
use crate::script::names::{Name, words};
use crate::script::read::tree::{Binary, Expression, Key, Logic, Pattern};

pub fn operator(kind: Binary) -> Op {
    match kind {
        Binary::Add => Op::Add,
        Binary::Subtract => Op::Subtract,
        Binary::Multiply => Op::Multiply,
        Binary::Divide => Op::Divide,
        Binary::Remainder => Op::Remainder,
        Binary::Power => Op::Power,
        Binary::And => Op::And,
        Binary::Or => Op::Or,
        Binary::Xor => Op::Xor,
        Binary::ShiftLeft => Op::ShiftLeft,
        Binary::ShiftRight => Op::ShiftRight,
        Binary::ShiftRightPlain => Op::ShiftRightPlain,
        Binary::Equal => Op::Equal,
        Binary::NotEqual => Op::NotEqual,
        Binary::Same => Op::Same,
        Binary::NotSame => Op::NotSame,
        Binary::Less => Op::Less,
        Binary::LessEqual => Op::LessEqual,
        Binary::Greater => Op::Greater,
        Binary::GreaterEqual => Op::GreaterEqual,
        Binary::In => Op::In,
        Binary::InstanceOf => Op::InstanceOf,
    }
}

/// Something that can get a new value.
enum Target<'a> {
    Name(Name),
    Member(&'a Expression, Name, u32),
    Index(&'a Expression, &'a Expression, u32),
    Super(&'a Expression),
}

fn target(expression: &Expression) -> Option<Target<'_>> {
    Some(match expression {
        Expression::Name(name) => Target::Name(*name),
        Expression::Member(object, name, _, place) => Target::Member(object, *name, *place),
        Expression::Index(both, _, place) => Target::Index(&both.0, &both.1, *place),
        Expression::SuperMember(key) => Target::Super(key),
        _ => return None,
    })
}

impl Builder {
    /// Puts what comes before the value on the stack.
    fn open_target(&mut self, target: &Target) {
        match target {
            Target::Name(_) => {}
            Target::Member(object, ..) => self.value(object),
            Target::Index(object, key, _) => {
                self.value(object);
                self.value(key);
            }
            Target::Super(key) => {
                self.get(words::THIS);
                self.value(key);
            }
        }
    }

    /// Takes the value and what `open_target` left. The value stays.
    fn close_target(&mut self, target: &Target) {
        match *target {
            Target::Name(name) => {
                self.add(Op::Copy);
                self.set(name);
            }
            Target::Member(_, name, place) => {
                let name = self.private(name);
                self.note(place);
                self.add(Op::SetMember(name));
            }
            Target::Index(_, _, place) => {
                self.note(place);
                self.add(Op::SetIndex);
            }
            Target::Super(_) => {
                self.add(Op::SetSuper);
            }
        }
    }

    /// Gets the old value, but keeps what `open_target` left.
    fn get_target(&mut self, target: &Target) {
        match *target {
            Target::Name(name) => self.get(name),
            Target::Member(_, name, place) => {
                let name = self.private(name);
                self.add(Op::Copy);
                self.note(place);
                self.add(Op::Member(name));
            }
            Target::Index(_, _, place) => {
                self.note(place);
                self.add(Op::IndexKeep);
            }
            Target::Super(_) => {
                self.add(Op::CopyTwo);
                self.add(Op::Super);
            }
        }
    }

    /// "target = value". The value only stays on the stack if something wants it.
    pub(super) fn assign(&mut self, to: &Pattern, value: &Expression, is_wanted: bool) {
        let single = match to {
            Pattern::Target(expression) => target(expression),
            _ => None,
        };
        let Some(target) = single else {
            self.value(value);
            if is_wanted {
                self.add(Op::Copy);
            }
            self.take_apart(to, false);
            return;
        };
        self.open_target(&target);
        self.value(value);
        if let (Target::Name(name), false) = (&target, is_wanted) {
            self.set(*name);
            return;
        }
        self.close_target(&target);
        if !is_wanted {
            self.add(Op::Pop);
        }
    }

    /// "target += value"
    pub(super) fn change(
        &mut self,
        kind: Binary,
        both: &(Expression, Expression),
        is_wanted: bool,
    ) {
        let Some(target) = target(&both.0) else {
            return;
        };
        self.open_target(&target);
        self.get_target(&target);
        self.value(&both.1);
        self.add(operator(kind));
        self.close_target(&target);
        if !is_wanted {
            self.add(Op::Pop);
        }
    }

    /// "target ??= value" and the like.
    pub(super) fn change_logic(&mut self, kind: Logic, both: &(Expression, Expression)) {
        let Some(target) = target(&both.0) else {
            return;
        };
        self.open_target(&target);
        self.get_target(&target);
        let to_end = self.add(jump_for(kind));
        self.value(&both.1);
        self.close_target(&target);
        let depth = match target {
            Target::Name(_) => 0,
            Target::Member(..) => 1,
            Target::Index(..) | Target::Super(_) => 2,
        };
        if depth == 0 {
            self.land(to_end);
            return;
        }
        let done = self.add(Op::Jump(0));
        self.land(to_end);
        // What was there for the new value is still under the old one.
        for _ in 0..depth {
            self.add(Op::Swap);
            self.add(Op::Pop);
        }
        self.land(done);
    }

    /// "++" and "--"
    pub(super) fn count(&mut self, is_up: bool, is_before: bool, of: &Expression, is_wanted: bool) {
        let Some(target) = target(of) else {
            return;
        };
        let step = if is_up { Op::Up } else { Op::Down };
        if let Target::Name(name) = target
            && !is_wanted
            && let Some(slot) = self.near(name)
        {
            self.add(Op::Count(if is_up { 1 } else { -1 }, slot));
            return;
        }
        self.open_target(&target);
        self.get_target(&target);
        if is_before || !is_wanted {
            self.add(step);
            self.close_target(&target);
            if !is_wanted {
                self.add(Op::Pop);
            }
            return;
        }
        // The old value goes under everything else.
        self.add(Op::ToNumber);
        match target {
            Target::Name(name) => {
                self.add(Op::Copy);
                self.add(step);
                self.set(name);
            }
            _ => {
                let slot = self.hidden();
                self.add(Op::Copy);
                self.add(Op::Set(slot));
                self.add(step);
                self.close_target(&target);
                self.add(Op::Pop);
                self.add(Op::Get(slot));
                self.work.next -= 1;
            }
        }
    }

    /// Gives all parts of a pattern their values. Takes the value from the stack.
    pub(super) fn take_apart(&mut self, pattern: &Pattern, is_new: bool) {
        match pattern {
            Pattern::Target(Expression::Name(name)) if is_new => self.start(*name),
            Pattern::Target(expression) => {
                let Some(target) = target(expression) else {
                    return;
                };
                if let Target::Name(name) = target {
                    self.set(name);
                    return;
                }
                let slot = self.hidden();
                self.add(Op::Set(slot));
                self.open_target(&target);
                self.add(Op::Get(slot));
                self.close_target(&target);
                self.add(Op::Pop);
                self.work.next -= 1;
            }
            Pattern::Array(parts, rest) => {
                let next = self.work.next;
                let slot = self.hidden();
                self.hidden();
                self.add(Op::Each(slot));
                for part in parts {
                    self.add(Op::Take(slot));
                    match part {
                        Some((target, default)) => self.take_part(target, default.as_ref(), is_new),
                        None => {
                            self.add(Op::Pop);
                        }
                    }
                }
                if let Some(rest) = rest {
                    self.add(Op::TakeRest(slot));
                    self.take_apart(rest, is_new);
                } else {
                    self.add(Op::EndEach(slot));
                }
                self.work.next = next;
            }
            Pattern::Object(parts, rest) => self.take_object(parts, rest.as_deref(), is_new),
        }
    }

    fn take_object(
        &mut self,
        parts: &[(Key, Pattern, Option<Expression>)],
        rest: Option<&Pattern>,
        is_new: bool,
    ) {
        let next = self.work.next;
        if parts.is_empty() && rest.is_none() {
            // It still has to be something with properties.
            self.add(Op::Copy);
            self.add(Op::Member(words::CONSTRUCTOR));
            self.add(Op::Pop);
        }
        let mut keys = alloc::vec::Vec::new();
        for (key, target, default) in parts {
            self.add(Op::Copy);
            match key {
                Key::Name(name) => {
                    self.add(Op::Member(*name));
                }
                Key::Computed(key) => {
                    self.value(key);
                    if rest.is_some() {
                        let slot = self.hidden();
                        self.add(Op::ToKey);
                        self.add(Op::Copy);
                        self.add(Op::Set(slot));
                        keys.push(slot);
                    }
                    self.add(Op::Index);
                }
            }
            self.take_part(target, default.as_ref(), is_new);
        }
        if let Some(rest) = rest {
            let mut keys = keys.into_iter();
            for (key, ..) in parts {
                match key {
                    Key::Name(name) => self.add(Op::Text(*name)),
                    Key::Computed(_) => self.add(Op::Get(keys.next().unwrap_or(0))),
                };
            }
            self.add(Op::Rest(parts.len() as u32));
            self.take_apart(rest, is_new);
        } else {
            self.add(Op::Pop);
        }
        self.work.next = next;
    }

    /// The same, with something else if there is no value.
    pub(super) fn take_part(
        &mut self,
        target: &Pattern,
        default: Option<&Expression>,
        is_new: bool,
    ) {
        if let Some(default) = default {
            let jump = self.add(Op::JumpKeepIfDefined(0));
            self.value(default);
            self.land(jump);
        }
        self.take_apart(target, is_new);
    }
}

/// The jump over the right side.
pub fn jump_for(kind: Logic) -> Op {
    match kind {
        Logic::And => Op::JumpKeepIfNot(0),
        Logic::Or => Op::JumpKeepIf(0),
        Logic::Nullish => Op::JumpKeepIfValue(0),
    }
}
