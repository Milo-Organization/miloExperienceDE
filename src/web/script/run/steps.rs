//! Goes through the steps of functions.

use super::generators::How;
use super::objects::{CONFIGURABLE, ENUMERABLE, HIDDEN, Kind, NORMAL, Object, WRITABLE};
use super::properties::{Found, Placed};
use super::values::{Fallible, Id, Key, ScopeId, Value};
use super::{Basic, Engine, Handler, Unit};
use crate::script::code::Op;
use crate::script::names::{Name, words};
use alloc::format;
use alloc::vec::Vec;

/// What became of an error.
enum Caught {
    /// The script goes on somewhere else.
    Here,
    /// It ended the last function, but that one gives a promise.
    Result(Value),
    Not(Value),
}

impl Engine {
    /// Runs until no more functions than these are left. Returns a hole if it only
    /// stopped for a while. There can be an error that the function starts with.
    pub fn run(&mut self, floor: usize, mut error: Option<Value>) -> Fallible {
        loop {
            let result = match error.take() {
                Some(error) => Err(error),
                None => self.steps(floor),
            };
            let error = match result {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };
            match self.catch(error, floor) {
                Caught::Here => {}
                Caught::Result(value) => return Ok(value),
                Caught::Not(error) => return Err(error),
            }
        }
    }

    fn catch(&mut self, error: Value, floor: usize) -> Caught {
        while self.frames.len() > floor {
            let count = self.frames.len();
            if let Some(&handler) = self.handlers.last()
                && handler.frames == count
                && !self.is_killed
            {
                self.handlers.pop();
                self.stack.truncate(handler.height);
                self.stack.push(error);
                self.at = handler.to as usize;
                if let Some(frame) = self.frames.last_mut() {
                    frame.scope = handler.scope;
                }
                return Caught::Here;
            }
            let Some(frame) = self.frames.pop() else {
                break;
            };
            self.end_frame(&frame);
            if let Some(promise) = frame.promise {
                self.reject(promise, error);
                let result = Value::Object(promise);
                if self.frames.len() == floor {
                    return Caught::Result(result);
                }
                self.stack.push(result);
                return Caught::Here;
            }
            if let Some(generator) = frame.generator {
                self.finish_generator(generator, Value::Undefined);
            }
        }
        Caught::Not(error)
    }

    fn scope(&self, mut away: u16) -> ScopeId {
        let scope = self.frames.last().and_then(|frame| frame.scope);
        let mut scope = scope.unwrap_or(ScopeId(0));
        while away > 0 {
            scope = self.heap.scopes.get(scope.0).parent.unwrap_or(scope);
            away -= 1;
        }
        scope
    }

    fn set_scope(&mut self, scope: Option<ScopeId>) {
        if let Some(frame) = self.frames.last_mut() {
            frame.scope = scope;
        }
    }

    fn top(&self) -> Value {
        self.stack.last().copied().unwrap_or(Value::Undefined)
    }

    /// The object that the function that runs is a method of.
    fn home(&self, base: usize) -> Option<Id> {
        match self.kind(self.stack[base - 1]) {
            Kind::Function(closure) => closure.home,
            _ => None,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn steps(&mut self, floor: usize) -> Fallible {
        'function: loop {
            let Some(frame) = self.frames.last() else {
                return Ok(Value::Undefined);
            };
            let unit = frame.unit.clone();
            let ops = &unit.code.ops[..];
            let base = frame.base;
            macro_rules! enter {
                ($count:expr) => {
                    enter!($count, Value::Undefined)
                };
                ($count:expr, $target:expr) => {{
                    self.patience -= 1;
                    if self.patience == 0 {
                        self.patience = 1;
                    }
                    if self.enter($count, $target)? {
                        continue 'function;
                    }
                }};
            }
            macro_rules! jump {
                ($to:expr) => {{
                    self.at = $to as usize;
                    self.patience -= 1;
                    if self.patience == 0 && self.look_at_time()? {
                        if let Some(frame) = self.frames.last_mut() {
                            frame.at = self.at;
                        }
                        return Ok(Value::Hole);
                    }
                }};
            }
            if self.patience <= 1 && self.look_at_time()? {
                if let Some(frame) = self.frames.last_mut() {
                    frame.at = self.at;
                }
                return Ok(Value::Hole);
            }
            loop {
                let op = ops[self.at];
                self.at += 1;
                match op {
                    Op::Undefined => self.stack.push(Value::Undefined),
                    Op::Null => self.stack.push(Value::Null),
                    Op::True => self.stack.push(Value::Bool(true)),
                    Op::False => self.stack.push(Value::Bool(false)),
                    Op::Hole => self.stack.push(Value::Hole),
                    Op::Int(number) => self.stack.push(Value::Int(number)),
                    Op::Number(at) => {
                        let number = unit.code.numbers[at as usize];
                        self.stack.push(Value::Number(number));
                    }
                    Op::Text(name) => {
                        let text = self.name_text(name);
                        self.stack.push(text);
                    }
                    Op::Get(slot) => {
                        let value = self.stack[base + slot as usize];
                        self.stack.push(value);
                    }
                    Op::Set(slot) => {
                        let value = self.pop();
                        self.stack[base + slot as usize] = value;
                    }
                    Op::Pop => {
                        self.pop();
                    }
                    Op::Copy => {
                        let value = self.top();
                        self.stack.push(value);
                    }
                    Op::This => {
                        let this = self.stack[base - 2];
                        let this = if this.is_nullish() && !unit.code.is_strict {
                            Value::Object(self.global)
                        } else {
                            this
                        };
                        self.stack.push(this);
                    }
                    Op::GetFar(away, slot) => {
                        let scope = self.heap.scopes.get(self.scope(away).0);
                        let value = scope.values[slot as usize];
                        self.stack.push(value);
                    }
                    Op::SetFar(away, slot) => {
                        let value = self.pop();
                        let scope = self.scope(away);
                        self.heap.scopes.get_mut(scope.0).values[slot as usize] = value;
                    }
                    Op::Member(name) => {
                        let object = self.pop();
                        match self.find(object, Key::Name(name))? {
                            Found::Value(value) => self.stack.push(value),
                            Found::Missing => self.stack.push(Value::Undefined),
                            Found::Getter(getter) => {
                                self.stack.push(object);
                                self.stack.push(getter);
                                enter!(0);
                            }
                            Found::Proxy(proxy) => {
                                let value = self.proxy_get(proxy, Key::Name(name), object)?;
                                self.stack.push(value);
                            }
                        }
                    }
                    Op::Method(name) => {
                        let object = self.top();
                        match self.find(object, Key::Name(name))? {
                            Found::Value(value) => self.stack.push(value),
                            Found::Missing => self.stack.push(Value::Undefined),
                            Found::Getter(getter) => {
                                self.stack.push(object);
                                self.stack.push(getter);
                                enter!(0);
                            }
                            Found::Proxy(proxy) => {
                                let value = self.proxy_get(proxy, Key::Name(name), object)?;
                                self.stack.push(value);
                            }
                        }
                    }
                    Op::Index | Op::IndexMethod | Op::IndexKeep => {
                        let key = self.pop();
                        let object = if op == Op::Index {
                            self.pop()
                        } else {
                            self.top()
                        };
                        if op == Op::IndexKeep {
                            self.stack.push(key);
                        }
                        // The most usual case: something in a list.
                        if let (Value::Object(id), Value::Int(at @ 0..)) = (object, key)
                            && let Some(items) = self.object(id).items()
                            && let Some(&item) = items.get(at as usize)
                            && !matches!(item, Value::Hole)
                        {
                            self.stack.push(item);
                            continue;
                        }
                        if object.is_nullish() {
                            let key = self.describe_key(key);
                            let of = self.describe_short(object);
                            let text = format!("Cannot read properties of {of} (reading '{key}')");
                            return self.type_error(&text);
                        }
                        let key = self.to_key(key)?;
                        match self.find(object, key)? {
                            Found::Value(value) => self.stack.push(value),
                            Found::Missing => self.stack.push(Value::Undefined),
                            Found::Getter(getter) => {
                                self.stack.push(object);
                                self.stack.push(getter);
                                enter!(0);
                            }
                            Found::Proxy(proxy) => {
                                let value = self.proxy_get(proxy, key, object)?;
                                self.stack.push(value);
                            }
                        }
                    }
                    Op::SetMember(name) => {
                        let value = self.pop();
                        let object = self.pop();
                        self.stack.push(value);
                        if self.store(object, Key::Name(name), value)? {
                            continue 'function;
                        }
                    }
                    Op::SetIndex => {
                        let value = self.pop();
                        let key = self.pop();
                        let object = self.pop();
                        self.stack.push(value);
                        if let (Value::Object(id), Value::Int(at @ 0..)) = (object, key) {
                            let object = self.object_mut(id);
                            let is_free = !object.is_frozen;
                            if let Some(items) = object.items_mut()
                                && is_free
                                && let Some(item) = items.get_mut(at as usize)
                            {
                                *item = value;
                                continue;
                            }
                        }
                        let key = self.to_key(key)?;
                        if self.store(object, key, value)? {
                            continue 'function;
                        }
                    }
                    Op::Call(count) => enter!(count as usize),
                    Op::CallAll => {
                        let list = self.pop();
                        let list = self.list_of(list)?;
                        let count = list.len();
                        self.stack.extend(list);
                        enter!(count);
                    }
                    Op::New(count) => {
                        let class = self.stack[self.stack.len() - 1 - count as usize];
                        enter!(count as usize, class);
                    }
                    Op::NewAll => {
                        let list = self.pop();
                        let list = self.list_of(list)?;
                        let count = list.len();
                        let class = self.top();
                        self.stack.extend(list);
                        enter!(count, class);
                    }
                    Op::SuperCall => {
                        let list = self.pop();
                        let target = self.pop();
                        let own = self.pop();
                        let parent = own.object().and_then(|own| self.object(own).prototype);
                        let parent = Value::from(parent);
                        if !self.is_class(parent) {
                            return self.type_error("Super constructor is not a constructor");
                        }
                        let list = self.list_of(list)?;
                        let count = list.len();
                        self.stack.push(Value::Undefined);
                        self.stack.push(parent);
                        self.stack.extend(list);
                        enter!(count, target);
                    }
                    Op::Return => {
                        let value = self.pop();
                        let (result, is_wanted) = self.leave(value);
                        if self.frames.len() == floor {
                            return Ok(result);
                        }
                        if is_wanted {
                            self.stack.push(result);
                        }
                        continue 'function;
                    }
                    Op::Jump(to) => jump!(to),
                    Op::JumpIf(to) => {
                        let value = self.pop();
                        if self.is_true(value) {
                            jump!(to);
                        }
                    }
                    Op::JumpIfNot(to) => {
                        let value = self.pop();
                        if !self.is_true(value) {
                            jump!(to);
                        }
                    }
                    Op::JumpIfNotLess(to) => {
                        let right = self.pop();
                        let left = self.pop();
                        if !self.compare(Op::Less, left, right)? {
                            jump!(to);
                        }
                    }
                    Op::JumpIfNotSame(to) => {
                        let right = self.pop();
                        let left = self.pop();
                        if !self.is_same(left, right) {
                            jump!(to);
                        }
                    }
                    Op::JumpKeepIf(to) => {
                        if self.is_true(self.top()) {
                            jump!(to);
                        } else {
                            self.pop();
                        }
                    }
                    Op::JumpKeepIfNot(to) => {
                        if self.is_true(self.top()) {
                            self.pop();
                        } else {
                            jump!(to);
                        }
                    }
                    Op::JumpKeepIfValue(to) => {
                        if self.top().is_nullish() {
                            self.pop();
                        } else {
                            jump!(to);
                        }
                    }
                    Op::JumpKeepIfDefined(to) => {
                        if matches!(self.top(), Value::Undefined) {
                            self.pop();
                        } else {
                            jump!(to);
                        }
                    }
                    Op::JumpKeepIfObject(to) => {
                        if matches!(self.top(), Value::Object(_)) {
                            jump!(to);
                        } else {
                            self.pop();
                        }
                    }
                    Op::JumpIfNullish(to) => {
                        if self.top().is_nullish() {
                            self.pop();
                            jump!(to);
                        }
                    }
                    Op::JumpIfNullishCall(to) => {
                        if self.top().is_nullish() {
                            self.pop();
                            self.pop();
                            jump!(to);
                        }
                    }
                    Op::Add => {
                        let right = self.pop();
                        let left = self.pop();
                        let sum = self.add_values(left, right)?;
                        self.stack.push(sum);
                    }
                    Op::Subtract
                    | Op::Multiply
                    | Op::Divide
                    | Op::Remainder
                    | Op::Power
                    | Op::And
                    | Op::Or
                    | Op::Xor
                    | Op::ShiftLeft
                    | Op::ShiftRight
                    | Op::ShiftRightPlain => {
                        let right = self.pop();
                        let left = self.pop();
                        let result = self.calculate(op, left, right)?;
                        self.stack.push(result);
                    }
                    Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual => {
                        let right = self.pop();
                        let left = self.pop();
                        let result = self.compare(op, left, right)?;
                        self.stack.push(Value::Bool(result));
                    }
                    Op::Same | Op::NotSame => {
                        let right = self.pop();
                        let left = self.pop();
                        let is_same = self.is_same(left, right);
                        self.stack.push(Value::Bool(is_same == (op == Op::Same)));
                    }
                    Op::Equal | Op::NotEqual => {
                        let right = self.pop();
                        let left = self.pop();
                        let is_equal = self.is_equal(left, right)?;
                        self.stack.push(Value::Bool(is_equal == (op == Op::Equal)));
                    }
                    Op::Count(step, slot) => {
                        let place = base + slot as usize;
                        self.stack[place] = match self.stack[place] {
                            Value::Int(number) => match number.checked_add(i32::from(step)) {
                                Some(number) => Value::Int(number),
                                None => Value::Number(f64::from(number) + f64::from(step)),
                            },
                            value => Value::number(self.to_number(value)? + f64::from(step)),
                        };
                    }
                    Op::Function(at) => {
                        let index = unit.first + at;
                        let is_arrow = self.units[index as usize].code.is_arrow;
                        let home = if is_arrow { self.home(base) } else { None };
                        let scope = self.frames.last().and_then(|frame| frame.scope);
                        let function = self.closure(index, scope, home);
                        self.stack.push(function);
                    }
                    Op::Next(slot) => {
                        let place = base + slot as usize;
                        let from = self.stack[place];
                        let mut state = self.stack[place + 1];
                        match self.next_quick(from, &mut state) {
                            Some(Some(item)) => {
                                self.stack[place + 1] = state;
                                self.stack.push(item);
                                self.at += 1;
                            }
                            Some(None) => {
                                if let Op::Answer(to) = ops[self.at] {
                                    jump!(to);
                                }
                            }
                            None => {
                                self.stack.push(from);
                                self.stack.push(state);
                                enter!(0);
                            }
                        }
                    }
                    Op::Answer(to) => {
                        let answer = self.pop();
                        match self.open_answer(answer)? {
                            Some(value) => self.stack.push(value),
                            None => jump!(to),
                        }
                    }
                    Op::Await => {
                        let value = self.pop();
                        let is_async = self.frames.last().is_some_and(|f| f.promise.is_some());
                        let result = if is_async {
                            self.wait_for(value)
                        } else {
                            // The one who goes over an async generator waits for it.
                            self.put_away(true, false);
                            let answer = self.answer(value, false);
                            if let Value::Object(id) = answer {
                                self.define(id, Key::Name(words::DONE), Value::Null, NORMAL);
                            }
                            Some(answer)
                        };
                        if self.frames.len() == floor {
                            return Ok(result.unwrap_or(Value::Undefined));
                        }
                        self.stack.extend(result);
                        continue 'function;
                    }
                    Op::Yield => {
                        let value = self.pop();
                        self.put_away(false, false);
                        let answer = self.answer(value, false);
                        if self.frames.len() == floor {
                            return Ok(answer);
                        }
                        self.stack.push(answer);
                        continue 'function;
                    }
                    Op::Start => {
                        let generator = self.start_generator()?;
                        if self.frames.len() == floor {
                            return Ok(generator);
                        }
                        self.stack.push(generator);
                        continue 'function;
                    }
                    Op::Resume(to) => match self.pop() {
                        Value::Int(how) if how == How::Throw as i32 => return Err(self.pop()),
                        Value::Int(how) if how == How::Return as i32 => {}
                        _ => jump!(to),
                    },
                    Op::YieldAll(slot) => {
                        if self.yield_all(base + slot as usize)? {
                            let value = self.pop();
                            // It asks again with whatever comes then.
                            self.at -= 1;
                            self.put_away(false, false);
                            let answer = self.answer(value, false);
                            if self.frames.len() == floor {
                                return Ok(answer);
                            }
                            self.stack.push(answer);
                            continue 'function;
                        }
                    }
                    _ => self.other_step(op, &unit, base)?,
                }
            }
        }
    }

    /// Gives a property a new value. Returns whether a function has to run for that.
    fn store(&mut self, object: Value, key: Key, value: Value) -> Fallible<bool> {
        let Value::Object(id) = object else {
            self.set(object, key, value)?;
            return Ok(false);
        };
        match self.place(id, key, value)? {
            Placed::Done => {}
            Placed::Refused => {
                let is_strict = self.frames.last().is_some_and(|f| f.unit.code.is_strict);
                if is_strict {
                    let name = self.key_string(key);
                    let text = format!("Cannot assign to read only property '{name}' of object");
                    return self.type_error(&text);
                }
            }
            Placed::Setter(setter) => {
                self.stack.extend([object, setter, value]);
                if self.enter(1, Value::Undefined)? {
                    if let Some(frame) = self.frames.last_mut() {
                        frame.is_setter = true;
                    }
                    return Ok(true);
                }
                self.pop();
            }
            Placed::Proxy(proxy) => {
                self.proxy_set(proxy, key, value, object)?;
            }
        }
        Ok(false)
    }

    fn describe_key(&mut self, key: Value) -> alloc::string::String {
        match key {
            Value::Object(_) => "object".into(),
            _ => self.to_string(key).unwrap_or_default(),
        }
    }

    /// Asks the other iterator of "yield*". Returns whether there is a value to pass
    /// on, or leaves the result and how to go on.
    fn yield_all(&mut self, place: usize) -> Fallible<bool> {
        let how = self.pop();
        let value = self.pop();
        let (from, mut state) = (self.stack[place], self.stack[place + 1]);
        let how = match how {
            Value::Int(how) if how == How::Throw as i32 => How::Throw,
            Value::Int(how) if how == How::Return as i32 => How::Return,
            _ => How::Next,
        };
        if how == How::Next && !matches!(state, Value::Object(_)) {
            let item = self.next_item(from, &mut state)?;
            self.stack[place + 1] = state;
            self.stack.push(item.unwrap_or(Value::Undefined));
            if item.is_none() {
                self.stack.push(Value::Int(How::Next as i32));
            }
            return Ok(item.is_some());
        }
        let name = match how {
            How::Next => words::NEXT,
            How::Throw => words::THROW,
            How::Return => words::RETURN,
        };
        let Some(method) = self.method(from, Key::Name(name))? else {
            if how == How::Throw {
                return Err(value);
            }
            self.stack.push(value);
            self.stack.push(Value::Int(how as i32));
            return Ok(false);
        };
        let answer = self.call(method, from, &[value])?;
        let is_done = self.get_name(answer, words::DONE)?;
        let is_done = self.is_true(is_done);
        let value = self.get_name(answer, words::VALUE)?;
        self.stack.push(value);
        if is_done {
            let how = if how == How::Return { how } else { How::Next };
            self.stack.push(Value::Int(how as i32));
        }
        Ok(!is_done)
    }

    /// All the steps that are not as common.
    #[allow(clippy::too_many_lines)]
    fn other_step(&mut self, op: Op, unit: &Unit, base: usize) -> Fallible<()> {
        match op {
            Op::CopyTwo => {
                let start = self.stack.len() - 2;
                self.stack.extend_from_within(start..);
            }
            Op::Swap => {
                let end = self.stack.len();
                self.stack.swap(end - 1, end - 2);
            }
            Op::Pattern(at) => {
                let (pattern, flags) = unit.code.patterns[at as usize];
                let (pattern, flags) = (self.name_text(pattern), self.name_text(flags));
                let value = self.new_pattern(pattern, flags)?;
                self.stack.push(value);
            }
            Op::Texts(at) => {
                let texts = self.template(unit, at);
                self.stack.push(texts);
            }
            Op::GetGlobal(name) | Op::TryGlobal(name) => {
                if let Some(property) = self.lets.get(Key::Name(name)) {
                    let value = property.value;
                    if matches!(value, Value::Hole) {
                        return self.fail_early(name);
                    }
                    self.stack.push(value);
                    return Ok(());
                }
                let global = Value::Object(self.global);
                let value = match self.look_up(self.global, Key::Name(name)) {
                    Found::Value(value) => value,
                    Found::Missing if op == Op::TryGlobal(name) => Value::Undefined,
                    Found::Missing => {
                        let name = self.key_string(Key::Name(name));
                        let text = format!("{name} is not defined");
                        return self.fail(Basic::ReferenceError, &text);
                    }
                    _ => self.get(global, Key::Name(name))?,
                };
                self.stack.push(value);
            }
            Op::SetGlobal(name) => {
                let value = self.pop();
                if let Some(property) = self.lets.get_mut(Key::Name(name)) {
                    if matches!(property.value, Value::Hole) {
                        return self.fail_early(name);
                    }
                    if property.flags & WRITABLE == 0 {
                        return self.type_error("Assignment to constant variable.");
                    }
                    property.value = value;
                    return Ok(());
                }
                let global = Value::Object(self.global);
                if unit.code.is_strict
                    && matches!(self.look_up(self.global, Key::Name(name)), Found::Missing)
                {
                    let name = self.key_string(Key::Name(name));
                    return self.fail(Basic::ReferenceError, &format!("{name} is not defined"));
                }
                self.set(global, Key::Name(name), value)?;
            }
            Op::NewVar(name) => {
                if self.own(self.global, Key::Name(name)).is_none() {
                    let global = self.global;
                    let flags = WRITABLE | ENUMERABLE;
                    self.define(global, Key::Name(name), Value::Undefined, flags);
                }
            }
            Op::NewLet(is_const, name) => {
                let flags = if is_const { 0 } else { WRITABLE };
                self.lets.set(Key::Name(name), Value::Hole, flags);
            }
            Op::StartLet(name) => {
                let value = self.pop();
                if let Some(property) = self.lets.get_mut(Key::Name(name)) {
                    property.value = value;
                }
            }
            Op::Check(name) => {
                if matches!(self.top(), Value::Hole) {
                    return self.fail_early(name);
                }
            }
            Op::FailConst(_) => return self.type_error("Assignment to constant variable."),
            Op::FailType(text) => {
                let text = self.key_string(Key::Name(text));
                return self.fail(Basic::SyntaxError, &text);
            }
            Op::OpenScope(shape) => {
                let shape = &unit.code.shapes[shape as usize];
                let mut values = alloc::vec![Value::Undefined; shape.size as usize];
                for &hole in &shape.holes {
                    values[hole as usize] = Value::Hole;
                }
                let parent = self.frames.last().and_then(|frame| frame.scope);
                let scope = self.heap.add_scope(parent, values);
                self.set_scope(Some(scope));
            }
            Op::CloseScopes(count) => {
                for _ in 0..count {
                    let scope = self.scope(0);
                    let parent = self.heap.scopes.get(scope.0).parent;
                    self.set_scope(parent);
                }
            }
            Op::RenewScope => {
                let scope = self.heap.scopes.get(self.scope(0).0);
                let (parent, values) = (scope.parent, scope.values.clone());
                let scope = self.heap.add_scope(parent, values);
                self.set_scope(Some(scope));
            }
            Op::Own => {
                let own = self.stack[base - 1];
                self.stack.push(own);
            }
            Op::NewTarget => {
                let target = self.frames.last().map(|frame| frame.new_target);
                self.stack.push(target.unwrap_or(Value::Undefined));
            }
            Op::Given(at) => {
                let list = self.stack[base + at as usize];
                let items = list
                    .object()
                    .and_then(|id| self.object(id).items().cloned());
                let prototype = self.basic(Basic::Object);
                let kind = Kind::Given(items.unwrap_or_default());
                let given = self.new_object(kind, prototype);
                let values = self.helper("values");
                let key = Key::Symbol(super::values::symbols::ITERATOR);
                let object = self.object_mut(given);
                object.table.add(key, values, HIDDEN);
                self.stack.push(Value::Object(given));
            }
            Op::RestOf(at) => {
                let list = self.pop();
                let items = list.object().and_then(|id| self.object(id).items());
                let items = items.and_then(|items| items.get(at as usize..));
                let rest = items.unwrap_or(&[]).to_vec();
                let rest = self.list(rest);
                self.stack.push(rest);
            }
            Op::GlobalThis => self.stack.push(Value::Object(self.global)),
            Op::DeleteMember(_) | Op::DeleteIndex => {
                let key = match op {
                    Op::DeleteMember(name) => Key::Name(name),
                    _ => {
                        let key = self.pop();
                        self.to_key(key)?
                    }
                };
                let object = self.pop();
                let id = self.to_object(object)?;
                let is_gone = self.delete(id, key)?;
                if !is_gone && unit.code.is_strict {
                    let name = self.key_string(key);
                    return self.type_error(&format!("Cannot delete property '{name}' of object"));
                }
                self.stack.push(Value::Bool(is_gone));
            }
            Op::Super => {
                let key = self.pop();
                let this = self.pop();
                let key = self.to_key(key)?;
                let parent = self.home(base).and_then(|home| self.object(home).prototype);
                let value = match parent.map(|parent| self.look_up(parent, key)) {
                    Some(Found::Value(value)) => value,
                    Some(Found::Getter(getter)) => self.call(getter, this, &[])?,
                    Some(Found::Proxy(proxy)) => self.proxy_get(proxy, key, this)?,
                    Some(Found::Missing) | None => Value::Undefined,
                };
                self.stack.push(value);
            }
            Op::SetSuper => {
                let value = self.pop();
                let key = self.pop();
                let this = self.pop();
                let key = self.to_key(key)?;
                self.set(this, key, value)?;
                self.stack.push(value);
            }
            Op::Object => {
                let object = self.plain();
                self.stack.push(Value::Object(object));
            }
            Op::Array(count) => {
                let start = self.stack.len() - count as usize;
                let items = self.stack.split_off(start);
                let list = self.list(items);
                self.stack.push(list);
            }
            Op::Append => {
                let value = self.pop();
                if let Value::Object(id) = self.top()
                    && let Some(items) = self.object_mut(id).items_mut()
                {
                    items.push(value);
                    self.heap.new += 16;
                }
            }
            Op::AppendAll => {
                let values = self.pop();
                let mut values = self.items_of(values)?;
                self.heap.new += values.len() * 16;
                if let Value::Object(id) = self.top()
                    && let Some(items) = self.object_mut(id).items_mut()
                {
                    items.append(&mut values);
                }
            }
            Op::Put(name) => {
                let value = self.pop();
                if let Value::Object(id) = self.top() {
                    let object = self.object_mut(id);
                    let key = Key::Name(name);
                    if matches!(object.kind, Kind::Plain) && object.table.find(key).is_none() {
                        object.table.add(key, value, NORMAL);
                        self.heap.new += 32;
                    } else {
                        self.put(id, key, value);
                    }
                }
            }
            Op::PutIndex => {
                let value = self.pop();
                let key = self.pop();
                let key = self.to_key(key)?;
                if let Value::Object(id) = self.top() {
                    self.put(id, key, value);
                }
            }
            Op::PutMethod(access, is_enumerable) => self.put_method(access, is_enumerable)?,
            Op::PutAll => {
                let from = self.pop();
                if let Value::Object(id) = self.top() {
                    self.copy_all(id, from, &[])?;
                }
            }
            Op::PutPrototype => {
                let prototype = self.pop();
                if let Value::Object(id) = self.top() {
                    match prototype {
                        Value::Object(prototype) => self.object_mut(id).prototype = Some(prototype),
                        Value::Null => self.object_mut(id).prototype = None,
                        _ => {}
                    }
                }
            }
            Op::Rest(count) => {
                let start = self.stack.len() - count as usize;
                let mut keys = Vec::new();
                for value in self.stack.split_off(start) {
                    keys.push(self.to_key(value)?);
                }
                let from = self.pop();
                let new = self.plain();
                self.to_object(from)?;
                self.copy_all(new, from, &keys)?;
                self.stack.push(Value::Object(new));
            }
            Op::ToKey => {
                let value = self.pop();
                let key = match value {
                    Value::Int(_) | Value::Symbol(_) | Value::Text(_) => value,
                    _ => {
                        let key = self.to_key(value)?;
                        self.key_value(key)
                    }
                };
                self.stack.push(key);
            }
            Op::Class(_) => self.new_class()?,
            Op::Home => {
                let object = self.stack[self.stack.len() - 2].object();
                self.set_home(self.top(), object);
            }
            Op::Fields => {
                let fields = self.pop();
                let prototype = self.top().object();
                self.set_home(fields, prototype);
                let class = self.stack[self.stack.len() - 2];
                if let Value::Object(class) = class
                    && let Kind::Function(closure) = &mut self.object_mut(class).kind
                {
                    closure.fields = fields.object();
                }
            }
            Op::StartFields => {
                let class = self.pop();
                let this = self.pop();
                let fields = match self.kind(class) {
                    Kind::Function(closure) => closure.fields,
                    _ => None,
                };
                if let Some(fields) = fields {
                    self.call(Value::Object(fields), this, &[])?;
                }
                self.stack.push(Value::Undefined);
            }
            Op::In => {
                let object = self.pop();
                let key = self.pop();
                let is_in = self.is_in(key, object)?;
                self.stack.push(Value::Bool(is_in));
            }
            Op::InstanceOf => {
                let class = self.pop();
                let value = self.pop();
                let is_instance = self.is_instance(value, class)?;
                self.stack.push(Value::Bool(is_instance));
            }
            Op::Minus => {
                let value = self.pop();
                let number = self.to_number(value)?;
                self.stack.push(Value::number(-number));
            }
            Op::ToNumber | Op::Plus => {
                let value = self.pop();
                let number = self.to_numeric(value)?;
                self.stack.push(number);
            }
            Op::Not => {
                let value = self.pop();
                let is_true = self.is_true(value);
                self.stack.push(Value::Bool(!is_true));
            }
            Op::Invert => {
                let value = self.pop();
                let bits = self.to_bits(value)?;
                self.stack.push(Value::Int(!bits));
            }
            Op::Typeof => {
                let value = self.pop();
                let name = self.type_name(value);
                let name = self.name_text(name);
                self.stack.push(name);
            }
            Op::Up | Op::Down => {
                let step = if op == Op::Up { 1 } else { -1 };
                let value = self.pop();
                let value = self.to_numeric(value)?;
                let value = self.add_values(value, Value::Int(step))?;
                self.stack.push(value);
            }
            Op::ToText => {
                let value = self.pop();
                let text = self.to_text(value)?;
                self.stack.push(Value::Text(text));
            }
            Op::Throw => return Err(self.pop()),
            Op::Try(to) => {
                let scope = self.frames.last().and_then(|frame| frame.scope);
                self.handlers.push(Handler {
                    frames: self.frames.len(),
                    to,
                    height: self.stack.len(),
                    scope,
                });
            }
            Op::EndTry => {
                self.handlers.pop();
            }
            Op::Each(slot) | Op::EachAwait(slot) => {
                let over = self.pop();
                let state = if op == Op::Each(slot) {
                    self.each(over)?
                } else {
                    self.each_await(over)?
                };
                let place = base + slot as usize;
                (self.stack[place], self.stack[place + 1]) = state;
            }
            Op::EachName(slot) => {
                let over = self.pop();
                let names = self.names_in(over)?;
                let place = base + slot as usize;
                self.stack[place] = self.list(names);
                self.stack[place + 1] = Value::Int(0);
            }
            Op::Take(slot) => {
                let place = base + slot as usize;
                let (from, mut state) = (self.stack[place], self.stack[place + 1]);
                let item = self.next_item(from, &mut state)?;
                self.stack[place + 1] = state;
                self.stack.push(item.unwrap_or(Value::Undefined));
            }
            Op::TakeRest(slot) => {
                let place = base + slot as usize;
                let (from, mut state) = (self.stack[place], self.stack[place + 1]);
                let mut rest = Vec::new();
                while let Some(item) = self.next_item(from, &mut state)? {
                    rest.push(item);
                }
                let rest = self.list(rest);
                self.stack.push(rest);
            }
            Op::EndEach(slot) => {
                let place = base + slot as usize;
                self.end_each(self.stack[place], self.stack[place + 1])?;
            }
            Op::EndEachQuietly(slot) => {
                let place = base + slot as usize;
                let _ = self.end_each(self.stack[place], self.stack[place + 1]);
            }
            Op::EndEachAwait(slot) => {
                let place = base + slot as usize;
                let result = self.end_each(self.stack[place], self.stack[place + 1])?;
                self.stack.push(result.unwrap_or(Value::Undefined));
            }
            Op::Import => {
                let address = self.pop();
                let helper = self.helper("import");
                let from = unit.source.address.clone();
                let from = self.text(&from);
                let result = self.call(helper, Value::Undefined, &[address, from])?;
                self.stack.push(result);
            }
            Op::ImportMeta => {
                let meta = self.plain();
                let address = unit.source.address.clone();
                let address = self.text(&address);
                self.put_str(meta, "url", address);
                self.stack.push(Value::Object(meta));
            }
            // All others have their place above.
            _ => {}
        }
        Ok(())
    }

    fn fail_early<T>(&mut self, name: Name) -> Fallible<T> {
        let name = self.key_string(Key::Name(name));
        let text = if name == "this" {
            "Must call super constructor in derived class before accessing 'this'".into()
        } else {
            format!("Cannot access '{name}' before initialization")
        };
        self.fail(Basic::ReferenceError, &text)
    }

    fn set_home(&mut self, function: Value, home: Option<Id>) {
        if let Value::Object(id) = function
            && let Kind::Function(closure) = &mut self.object_mut(id).kind
        {
            closure.home = home;
        }
    }

    fn put_method(&mut self, access: u8, is_enumerable: bool) -> Fallible<()> {
        let function = self.pop();
        let key = self.pop();
        let key = self.to_key(key)?;
        let Value::Object(id) = self.top() else {
            return Ok(());
        };
        self.set_home(function, Some(id));
        self.name_function(function, key);
        let flags = if is_enumerable { NORMAL } else { HIDDEN };
        match access {
            1 => self.define_accessor(id, key, Some(function), None, flags),
            2 => self.define_accessor(id, key, None, Some(function), flags),
            _ => self.define(id, key, function, flags),
        }
        Ok(())
    }

    /// Functions that got their key only now have no name yet.
    fn name_function(&mut self, function: Value, key: Key) {
        let Value::Object(id) = function else {
            return;
        };
        let Kind::Function(closure) = &self.object(id).kind else {
            return;
        };
        let code = &self.units[closure.unit as usize].code;
        if code.name != words::EMPTY_TEXT || matches!(key, Key::Name(_)) {
            return;
        }
        let name = match key {
            Key::Symbol(symbol) => {
                let text = self.symbols[symbol.0 as usize];
                format!("[{}]", self.string(text))
            }
            key => self.key_string(key),
        };
        let name = self.text(&name);
        self.define(id, Key::Name(words::NAME), name, CONFIGURABLE);
    }

    /// Copies all properties of something, except for some.
    pub fn copy_all(&mut self, to: Id, from: Value, except: &[Key]) -> Fallible<()> {
        if from.is_nullish() {
            return Ok(());
        }
        let id = self.to_object(from)?;
        let is_proxy = matches!(self.object(id).kind, Kind::Proxy(..));
        for key in self.own_keys(id)? {
            if except.contains(&key) {
                continue;
            }
            let property = if is_proxy {
                self.describe(id, key)?
            } else {
                self.own(id, key)
            };
            let Some(property) = property.filter(|p| p.flags & ENUMERABLE != 0) else {
                continue;
            };
            let value = if property.flags & super::objects::ACCESSOR != 0 || is_proxy {
                self.get(Value::Object(id), key)?
            } else {
                property.value
            };
            self.put(to, key, value);
        }
        Ok(())
    }

    /// parent constructor → class prototype
    fn new_class(&mut self) -> Fallible<()> {
        let class = self.pop();
        let parent = self.pop();
        let prototype = match parent {
            Value::Hole => Some(self.basic(Basic::Object)),
            Value::Null => None,
            _ if self.is_class(parent) => match self.get_name(parent, words::PROTOTYPE)? {
                Value::Object(prototype) => Some(prototype),
                _ => None,
            },
            _ => return self.type_error("Class extends value is not a constructor or null"),
        };
        let new = self.heap.add_object(Object::new(Kind::Plain, prototype));
        if let Value::Object(id) = class {
            let object = self.object_mut(id);
            object
                .table
                .add(Key::Name(words::PROTOTYPE), Value::Object(new), 0);
            if let Value::Object(parent) = parent {
                object.prototype = Some(parent);
            }
            self.complete(id);
        }
        self.set_home(class, Some(new));
        self.define(new, Key::Name(words::CONSTRUCTOR), class, HIDDEN);
        self.stack.push(class);
        self.stack.push(Value::Object(new));
        Ok(())
    }

    /// The object with the texts of a template, which is always the same one.
    fn template(&mut self, unit: &Unit, at: u32) -> Value {
        let key = (unit.first, unit.code.text.0, at);
        if let Some(&known) = self.templates.get(&key) {
            return known;
        }
        let (texts, raw) = &unit.code.texts[at as usize];
        let texts = texts
            .iter()
            .map(|&text| text.map_or(Value::Undefined, |t| self.name_text(t)));
        let texts = texts.collect();
        let raw = raw.iter().map(|&text| self.name_text(text)).collect();
        let raw = self.list(raw);
        let list = self.list(texts);
        for id in [raw, list].into_iter().filter_map(Value::object) {
            let object = self.object_mut(id);
            (object.is_frozen, object.is_closed) = (true, true);
        }
        if let Value::Object(id) = list {
            self.define(id, Key::Name(words::RAW), raw, 0);
        }
        self.templates.insert(key, list);
        list
    }
}
