//! Steps for expressions, which leave a value on the stack.

use super::Builder;
use super::assign::{jump_for, operator};
use crate::script::code::Op;
use crate::script::names::{Name, words};
use crate::script::read::tree::{Access, Call, Expression, Key, Property, Tagged, Unary};

impl Builder {
    /// Runs an expression without keeping its value.
    pub(super) fn run(&mut self, expression: &Expression) {
        match expression {
            Expression::Assign(both) => self.assign(&both.0, &both.1, false),
            Expression::Change(kind, both) => self.change(*kind, both, false),
            Expression::Count {
                is_up,
                is_before,
                target,
            } => self.count(*is_up, *is_before, target, false),
            Expression::Sequence(list) => list.iter().for_each(|one| self.run(one)),
            Expression::Unary(Unary::Not | Unary::Void, inner) => self.run(inner),
            Expression::Logic(kind, both) => {
                self.value(&both.0);
                let jump = self.add(jump_for(*kind));
                self.run(&both.1);
                self.add(Op::Undefined);
                self.land(jump);
                self.add(Op::Pop);
            }
            Expression::Choice(parts) => {
                let to_other = self.jump_if_not(&parts.0);
                self.run(&parts.1);
                let to_end = self.add(Op::Jump(0));
                self.land_all(to_other);
                self.run(&parts.2);
                self.land(to_end);
            }
            Expression::Undefined => {}
            _ => {
                self.value(expression);
                self.add(Op::Pop);
            }
        }
    }

    pub(super) fn value(&mut self, expression: &Expression) {
        match expression {
            Expression::Undefined => self.put(Op::Undefined),
            Expression::Null => self.put(Op::Null),
            Expression::True => self.put(Op::True),
            Expression::False => self.put(Op::False),
            Expression::Number(number) => self.number(*number),
            Expression::Text(name) => self.put(Op::Text(*name)),
            Expression::Pattern(pattern, flags) => {
                self.work.code.patterns.push((*pattern, *flags));
                let at = self.work.code.patterns.len() - 1;
                self.put(Op::Pattern(at as u32))
            }
            Expression::Template(texts, parts) => {
                self.add(Op::Text(texts[0]));
                for (part, text) in parts.iter().zip(&texts[1..]) {
                    self.value(part);
                    self.add(Op::ToText);
                    self.add(Op::Add);
                    if *text != words::EMPTY_TEXT {
                        self.add(Op::Text(*text));
                        self.add(Op::Add);
                    }
                }
            }
            Expression::Tagged(tagged) => self.tagged(tagged),
            Expression::Name(name) => self.get(*name),
            Expression::Array(items) => self.array(items),
            Expression::Object(properties) => self.object(properties),
            Expression::Function(function) => self.function(function),
            Expression::Class(class) => self.class(class),
            Expression::Unary(kind, inner) => self.unary(*kind, inner),
            Expression::Binary(kind, both) => {
                self.value(&both.0);
                self.value(&both.1);
                self.put(operator(*kind))
            }
            Expression::Logic(kind, both) => {
                self.value(&both.0);
                let jump = self.add(jump_for(*kind));
                self.value(&both.1);
                self.land(jump);
            }
            Expression::Assign(both) => self.assign(&both.0, &both.1, true),
            Expression::Change(kind, both) => self.change(*kind, both, true),
            Expression::ChangeLogic(kind, both) => self.change_logic(*kind, both),
            Expression::Count {
                is_up,
                is_before,
                target,
            } => self.count(*is_up, *is_before, target, true),
            Expression::Choice(parts) => {
                let to_other = self.jump_if_not(&parts.0);
                self.value(&parts.1);
                let to_end = self.add(Op::Jump(0));
                self.land_all(to_other);
                self.value(&parts.2);
                self.land(to_end);
            }
            Expression::Call(call) => self.call(call),
            Expression::New(class, given) => {
                self.add(Op::Undefined);
                self.value(class);
                if has_spread(given) {
                    self.list(given);
                    self.put(Op::NewAll)
                } else {
                    self.values(given);
                    self.put(Op::New(given.len() as u32))
                }
            }
            Expression::Member(object, name, is_optional, place) => {
                self.value(object);
                self.may_be_nothing(*is_optional);
                let name = self.private(*name);
                self.note(*place);
                self.put(Op::Member(name))
            }
            Expression::Index(both, is_optional, place) => {
                self.value(&both.0);
                self.may_be_nothing(*is_optional);
                self.value(&both.1);
                self.note(*place);
                self.put(Op::Index)
            }
            Expression::Chain(inner) => self.chain(|builder| builder.value(inner)),
            Expression::SuperCall(given) => {
                self.get(words::SELF);
                self.get(words::NEW_TARGET);
                self.list(given);
                self.add(Op::SuperCall);
                self.add(Op::Copy);
                self.set(words::THIS);
                self.add(Op::Copy);
                self.get(words::SELF);
                self.add(Op::StartFields);
                self.put(Op::Pop)
            }
            Expression::SuperMember(key) => {
                self.get(words::THIS);
                self.value(key);
                self.put(Op::Super)
            }
            Expression::PrivateIn(name, object) => {
                let name = self.private(*name);
                self.add(Op::Text(name));
                self.value(object);
                self.put(Op::In)
            }
            Expression::Sequence(list) => {
                let (last, rest) = list.split_last().unwrap_or((&Expression::Undefined, &[]));
                rest.iter().for_each(|one| self.run(one));
                self.value(last);
            }
            Expression::Spread(inner) => self.value(inner),
            Expression::Yield(value) => self.yield_value(value.as_deref()),
            Expression::YieldAll(inner) => self.yield_all(inner),
            Expression::Await(inner) => {
                self.value(inner);
                self.wait();
            }
            Expression::Import(address) => {
                self.value(address);
                self.put(Op::Import)
            }
            Expression::ImportMeta => self.put(Op::ImportMeta),
            Expression::ShortDefault(..) => {
                let text = self.names.add_str("Invalid shorthand property initializer");
                self.put(Op::FailType(text))
            }
        }
    }

    fn number(&mut self, number: f64) {
        let whole = number as i32;
        if f64::from(whole).to_bits() == number.to_bits() {
            self.add(Op::Int(whole));
            return;
        }
        let numbers = &mut self.work.code.numbers;
        let known = numbers.iter().position(|n| n.to_bits() == number.to_bits());
        let at = known.unwrap_or_else(|| {
            numbers.push(number);
            numbers.len() - 1
        });
        self.add(Op::Number(at as u32));
    }

    fn array(&mut self, items: &[Option<Expression>]) {
        let is_plain = |item: &Option<Expression>| !matches!(item, Some(Expression::Spread(_)));
        // Long lists do not fill the stack.
        let count = items
            .iter()
            .take(500)
            .take_while(|item| is_plain(item))
            .count();
        let (first, rest) = items.split_at(count);
        for item in first {
            self.item(item.as_ref());
        }
        self.add(Op::Array(count as u32));
        for item in rest {
            self.item(item.as_ref());
            self.add(if is_plain(item) {
                Op::Append
            } else {
                Op::AppendAll
            });
        }
    }

    fn item(&mut self, item: Option<&Expression>) {
        match item {
            Some(item) => self.value(item),
            None => {
                self.add(Op::Hole);
            }
        }
    }

    /// Makes a list of what a function is given.
    fn list(&mut self, given: &[Expression]) {
        self.add(Op::Array(0));
        for value in given {
            self.value(value);
            self.add(if matches!(value, Expression::Spread(_)) {
                Op::AppendAll
            } else {
                Op::Append
            });
        }
    }

    fn object(&mut self, properties: &[Property]) {
        self.add(Op::Object);
        for property in properties {
            match property {
                Property::Value(Key::Name(name), value) => {
                    self.value(value);
                    self.add(Op::Put(*name));
                }
                Property::Value(Key::Computed(key), value) => {
                    self.value(key);
                    self.add(Op::ToKey);
                    self.value(value);
                    self.add(Op::PutIndex);
                }
                Property::Method(key, function, access) => {
                    self.key(key);
                    self.function(function);
                    self.add(Op::PutMethod(number_of(*access), true));
                }
                Property::Spread(value) => {
                    self.value(value);
                    self.add(Op::PutAll);
                }
                Property::Prototype(value) => {
                    self.value(value);
                    self.add(Op::PutPrototype);
                }
            }
        }
    }

    pub(super) fn key(&mut self, key: &Key) {
        match key {
            Key::Name(name) => {
                let name = self.private(*name);
                self.add(Op::Text(name));
            }
            Key::Computed(key) => {
                self.value(key);
                self.add(Op::ToKey);
            }
        }
    }

    fn unary(&mut self, kind: Unary, inner: &Expression) {
        match (kind, inner) {
            (Unary::Typeof, Expression::Name(name)) if self.find(*name).is_none() => {
                let done = self.get_with(*name);
                self.add(if *name == words::UNDEFINED {
                    Op::Undefined
                } else {
                    Op::TryGlobal(*name)
                });
                self.land_all(done);
            }
            (Unary::Delete, _) => return self.delete(inner),
            _ => self.value(inner),
        }
        let op = match kind {
            Unary::Minus => Op::Minus,
            Unary::Plus => Op::Plus,
            Unary::Not => Op::Not,
            Unary::Invert => Op::Invert,
            Unary::Typeof => Op::Typeof,
            Unary::Void | Unary::Delete => {
                self.add(Op::Pop);
                Op::Undefined
            }
        };
        self.add(op);
    }

    fn delete(&mut self, inner: &Expression) {
        match inner {
            Expression::Member(object, name, is_optional, _) => {
                self.value(object);
                self.may_be_nothing(*is_optional);
                self.add(Op::DeleteMember(*name));
            }
            Expression::Index(both, is_optional, _) => {
                self.value(&both.0);
                self.may_be_nothing(*is_optional);
                self.value(&both.1);
                self.add(Op::DeleteIndex);
            }
            Expression::Chain(inner) => self.chain(|builder| builder.delete(inner)),
            _ => {
                self.run(inner);
                self.add(Op::True);
            }
        }
    }

    /// Something with "?." in it, which all gets left out if there is nothing.
    fn chain(&mut self, action: impl FnOnce(&mut Self)) {
        self.work.chains.push(alloc::vec::Vec::new());
        action(self);
        let jumps = self.work.chains.pop().unwrap_or_default();
        let to_end = self.add(Op::Jump(0));
        self.land_all(jumps);
        self.add(Op::Undefined);
        self.land(to_end);
    }

    fn may_be_nothing(&mut self, is_optional: bool) {
        if is_optional {
            let jump = self.add(Op::JumpIfNullish(0));
            if let Some(chain) = self.work.chains.last_mut() {
                chain.push(jump);
            }
        }
    }

    /// Puts "this" and the function on the stack.
    fn callee(&mut self, function: &Expression) {
        match function {
            Expression::Member(object, name, is_optional, place) => {
                self.value(object);
                self.may_be_nothing(*is_optional);
                let name = self.private(*name);
                self.note(*place);
                self.add(Op::Method(name));
            }
            Expression::Index(both, is_optional, place) => {
                self.value(&both.0);
                self.may_be_nothing(*is_optional);
                self.value(&both.1);
                self.note(*place);
                self.add(Op::IndexMethod);
            }
            Expression::SuperMember(key) => {
                self.get(words::THIS);
                self.add(Op::Copy);
                self.value(key);
                self.add(Op::Super);
            }
            _ => {
                self.add(Op::Undefined);
                self.value(function);
            }
        }
    }

    fn call(&mut self, call: &Call) {
        self.callee(&call.function);
        if call.is_optional {
            let jump = self.add(Op::JumpIfNullishCall(0));
            if let Some(chain) = self.work.chains.last_mut() {
                chain.push(jump);
            }
        }
        if has_spread(&call.given) {
            self.list(&call.given);
            self.note(call.place);
            self.add(Op::CallAll);
        } else {
            self.values(&call.given);
            self.note(call.place);
            self.add(Op::Call(call.given.len() as u32));
        }
    }

    fn tagged(&mut self, tagged: &Tagged) {
        self.callee(&tagged.tag);
        let texts = (tagged.texts.clone(), tagged.raw.clone());
        self.work.code.texts.push(texts);
        let at = self.work.code.texts.len() - 1;
        self.add(Op::Texts(at as u32));
        self.values(&tagged.parts);
        self.add(Op::Call(tagged.parts.len() as u32 + 1));
    }

    fn yield_value(&mut self, value: Option<&Expression>) {
        self.value(value.unwrap_or(&Expression::Undefined));
        if self.work.code.is_async {
            self.wait();
        }
        self.add(Op::Yield);
        self.resume();
    }

    /// What happens when the function goes on: a new value, an error or its end.
    fn resume(&mut self) {
        let jump = self.add(Op::Resume(0));
        self.end_function();
        self.land(jump);
    }

    fn yield_all(&mut self, inner: &Expression) {
        let next = self.work.next;
        let slot = self.hidden();
        self.hidden();
        self.value(inner);
        if self.work.code.is_async {
            self.add(Op::EachAwait(slot));
            let start = self.here();
            self.add(Op::Next(slot));
            self.wait();
            let to_end = self.add(Op::Answer(0));
            self.add(Op::Yield);
            self.resume();
            self.add(Op::Pop);
            self.add(Op::Jump(start));
            self.land(to_end);
            self.add(Op::Undefined);
        } else {
            self.add(Op::Each(slot));
            self.add(Op::Undefined);
            self.add(Op::Int(0));
            self.add(Op::YieldAll(slot));
            self.resume();
        }
        self.work.next = next;
    }
}

pub fn number_of(access: Access) -> u8 {
    match access {
        Access::Value => 0,
        Access::Get => 1,
        Access::Set => 2,
    }
}

fn has_spread(given: &[Expression]) -> bool {
    let mut given = given.iter();
    given.any(|value| matches!(value, Expression::Spread(_)))
}

impl Builder {
    /// The place on the stack, if a plain variable has one.
    pub(super) fn near(&self, name: Name) -> Option<u32> {
        match self.find_plain(name)? {
            super::Place::Near(slot) => Some(slot),
            _ => None,
        }
    }
}
