//! Starts functions and ends them.

use super::objects::{Bound, Call, Closure, Kind, Native};
use super::values::{Fallible, Id, Key, ScopeId, Value};
use super::{Basic, Engine, Unit};
use crate::script::code::Op;
use crate::script::names::words;
use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// A function that runs. On the stack, "this" and the function come first, and then
/// its variables.
pub struct Frame {
    pub unit: Rc<Unit>,
    /// Its next step, while another function runs.
    pub at: usize,
    /// Where its variables start.
    pub base: usize,
    pub scope: Option<ScopeId>,
    pub new_target: Value,
    /// Its result does not matter, because it only sets a property.
    pub is_setter: bool,
    /// What an async function gave to its caller.
    pub promise: Option<Id>,
    /// It has already waited, so nothing gets its result directly.
    pub is_loose: bool,
    /// The object that keeps it while it does not run.
    pub generator: Option<Id>,
}

/// More functions than this in each other are a mistake.
const DEEPEST: usize = 9_000;
/// Every one of these takes some of the real stack.
const DEEPEST_NATIVE: usize = 160;
/// Something that only looks like a list can claim any length, but the memory is limited.
const MOST_ITEMS: usize = 10_000_000;

impl Engine {
    /// Calls a function and waits for its result.
    pub fn call(&mut self, function: Value, this: Value, given: &[Value]) -> Fallible {
        self.stack.push(this);
        self.stack.push(function);
        self.stack.extend_from_slice(given);
        self.finish(given.len())
    }

    fn finish(&mut self, count: usize) -> Fallible {
        let height = self.stack.len() - count - 2;
        if self.depth >= DEEPEST_NATIVE {
            self.stack.truncate(height);
            return self.fail(Basic::RangeError, "Maximum call stack size exceeded");
        }
        let floor = self.frames.len();
        self.depth += 1;
        let result = match self.enter(count, Value::Undefined) {
            Ok(true) => self.run(floor, None),
            Ok(false) => Ok(self.pop()),
            // A function that goes on with an error can still catch it.
            Err(error) if self.frames.len() > floor => self.run(floor, Some(error)),
            Err(error) => Err(error),
        };
        self.depth -= 1;
        self.stack.truncate(height);
        result
    }

    /// Starts the function on the stack, which has "this" below and the things given
    /// above it. Returns whether that is one of a script, which still has to run.
    /// Otherwise, the result is already there.
    pub fn enter(&mut self, mut count: usize, mut new_target: Value) -> Fallible<bool> {
        if let Some(frame) = self.frames.last_mut() {
            frame.at = self.at;
        }
        loop {
            let place = self.stack.len() - count - 1;
            let function = self.stack[place];
            let is_new = !matches!(new_target, Value::Undefined);
            let Value::Object(id) = function else {
                return self.fail_call(is_new);
            };
            match &self.heap.objects.get(id.0).kind {
                Kind::Function(closure) => {
                    let unit = self.units[closure.unit as usize].clone();
                    let scope = closure.scope;
                    return self
                        .start_unit(unit, scope, count, new_target)
                        .map(|()| true);
                }
                &Kind::Native(native, is_class) => {
                    if is_new && !is_class {
                        return self.fail_call(true);
                    }
                    match native {
                        Native::Function(function) => {
                            let call = Call {
                                this: self.stack[place - 1],
                                start: place + 1,
                                count,
                                new_target,
                            };
                            let result = function(self, call)?;
                            self.stack.truncate(place - 1);
                            self.stack.push(result);
                            return Ok(false);
                        }
                        Native::Call => {
                            // this function a b → a function' b
                            self.stack[place] = self.stack[place - 1];
                            if count == 0 {
                                self.stack[place - 1] = Value::Undefined;
                            } else {
                                self.stack[place - 1] = self.stack.remove(place + 1);
                                count -= 1;
                            }
                        }
                        Native::Apply => {
                            let this = self.given(place, count, 0);
                            let list = self.given(place, count, 1);
                            let list = self.list_of(list)?;
                            self.stack[place] = self.stack[place - 1];
                            self.stack[place - 1] = this;
                            self.stack.truncate(place + 1);
                            count = list.len();
                            self.stack.extend(list);
                        }
                        Native::Construct => {
                            let class = self.given(place, count, 0);
                            let list = self.given(place, count, 1);
                            let target = if count > 2 {
                                self.stack[place + 3]
                            } else {
                                class
                            };
                            if !self.is_class(class) || !self.is_class(target) {
                                return self.type_error("this is not a constructor");
                            }
                            let list = self.list_of(list)?;
                            self.stack[place - 1] = Value::Undefined;
                            self.stack[place] = class;
                            self.stack.truncate(place + 1);
                            count = list.len();
                            self.stack.extend(list);
                            new_target = target;
                        }
                        Native::Resume(how) => {
                            let value = self.given(place, count, 0);
                            let generator = self.stack[place - 1];
                            self.stack.truncate(place - 1);
                            return self.resume(generator, how, value);
                        }
                    }
                }
                Kind::Bound(bound) => {
                    if is_new && matches!(new_target, Value::Object(target) if target == id) {
                        new_target = bound.function;
                    }
                    let given = bound.given.clone();
                    self.stack[place] = bound.function;
                    self.stack[place - 1] = bound.this;
                    count += given.len();
                    self.stack.splice(place + 1..place + 1, given);
                }
                &Kind::Proxy(target, handler) => {
                    let name = if is_new {
                        words::CONSTRUCT
                    } else {
                        words::APPLY
                    };
                    let trap = self.method(handler, Key::Name(name))?;
                    let Some(trap) = trap else {
                        self.stack[place] = target;
                        if is_new && matches!(new_target, Value::Object(target) if target == id) {
                            new_target = target;
                        }
                        continue;
                    };
                    let list = self.stack.split_off(place + 1);
                    let list = self.list(list);
                    let this = self.stack[place - 1];
                    self.stack[place - 1] = handler;
                    self.stack[place] = trap;
                    let third = if is_new { new_target } else { this };
                    if is_new {
                        self.stack.extend([target, list, third]);
                    } else {
                        self.stack.extend([target, third, list]);
                    }
                    count = 3;
                    new_target = Value::Undefined;
                }
                _ => return self.fail_call(is_new),
            }
        }
    }

    fn given(&self, place: usize, count: usize, at: usize) -> Value {
        if at < count {
            self.stack[place + 1 + at]
        } else {
            Value::Undefined
        }
    }

    /// The things in a list or something like it.
    pub fn list_of(&mut self, list: Value) -> Fallible<Vec<Value>> {
        let Value::Object(id) = list else {
            if list.is_nullish() {
                return Ok(Vec::new());
            }
            return self.type_error("CreateListFromArrayLike called on non-object");
        };
        if let Some(items) = self.object(id).items() {
            return Ok(items.iter().map(|item| item.filled()).collect());
        }
        let length = self.get_name(list, words::LENGTH)?;
        let length = self.to_whole(length)? as usize;
        if length > MOST_ITEMS {
            return self.fail(Basic::RangeError, "Invalid array length");
        }
        let mut items = Vec::new();
        for at in 0..length {
            items.push(self.get(list, Key::Index(at as u32))?);
        }
        Ok(items)
    }

    /// Can this be used with "new"?
    pub fn is_class(&self, value: Value) -> bool {
        match self.kind(value) {
            Kind::Function(closure) => self.units[closure.unit as usize].code.is_constructor,
            Kind::Native(_, is_class) => *is_class,
            Kind::Bound(bound) => self.is_class(bound.function),
            Kind::Proxy(target, _) => self.is_class(*target),
            _ => false,
        }
    }

    fn start_unit(
        &mut self,
        unit: Rc<Unit>,
        scope: Option<ScopeId>,
        count: usize,
        new_target: Value,
    ) -> Fallible<()> {
        let code = &unit.code;
        let is_new = !matches!(new_target, Value::Undefined);
        if is_new != code.is_class && (code.is_class || !code.is_constructor) {
            if !code.is_class {
                return self.fail_call(true);
            }
            let name = String::from_utf16_lossy(self.names.text(code.name));
            let text = format!("Class constructor {name} cannot be invoked without 'new'");
            return self.type_error(&text);
        }
        if self.frames.len() >= DEEPEST {
            return self.fail(Basic::RangeError, "Maximum call stack size exceeded");
        }
        let base = self.stack.len() - count;
        if is_new && !code.is_derived {
            let prototype = self.prototype_for(new_target, Basic::Object)?;
            self.stack[base - 2] = Value::Object(self.new_object(Kind::Plain, prototype));
        } else if is_new {
            self.stack[base - 2] = Value::Undefined;
        }
        let parameters = code.parameters as usize;
        if code.wants_all {
            let all = self.stack[base..].to_vec();
            let all = self.list(all);
            self.stack.resize(base + parameters, Value::Undefined);
            self.stack.push(all);
        } else if count > parameters {
            self.stack.truncate(base + parameters);
        }
        self.stack
            .resize(base + code.variables as usize, Value::Undefined);
        for &hole in &code.holes {
            self.stack[base + hole as usize] = Value::Hole;
        }
        let promise = if code.is_async && !code.is_generator {
            Some(self.new_promise())
        } else {
            None
        };
        self.frames.push(Frame {
            unit,
            at: 0,
            base,
            scope,
            new_target,
            is_setter: false,
            promise,
            is_loose: false,
            generator: None,
        });
        self.at = 0;
        if let Some(frame) = self.frames.last()
            && frame.unit.source.module.is_some()
            && frame.unit.is_main
            && let Some(Op::OpenScope(0)) = frame.unit.code.ops.first()
        {
            // Modules have their scope already.
            self.at = 1;
        }
        Ok(())
    }

    /// The prototype for a new object of a class.
    pub fn prototype_for(&mut self, class: Value, basic: Basic) -> Fallible<Id> {
        if let Value::Object(_) = class
            && let Value::Object(prototype) = self.get_name(class, words::PROTOTYPE)?
        {
            return Ok(prototype);
        }
        Ok(self.basic(basic))
    }

    /// Ends the innermost function. Returns its result and whether the function
    /// around it wants that.
    pub fn leave(&mut self, value: Value) -> (Value, bool) {
        let Some(frame) = self.frames.pop() else {
            return (value, false);
        };
        let this = self.stack[frame.base - 2];
        self.end_frame(&frame);
        let is_new = !matches!(frame.new_target, Value::Undefined);
        let mut result = match value {
            Value::Object(_) => value,
            _ if is_new => this,
            _ => value,
        };
        if let Some(promise) = frame.promise {
            self.resolve(promise, value);
            result = Value::Object(promise);
        } else if let Some(generator) = frame.generator {
            result = self.finish_generator(generator, value);
        }
        (result, !frame.is_setter && !frame.is_loose)
    }

    /// Clears away what a function left.
    pub fn end_frame(&mut self, frame: &Frame) {
        self.stack.truncate(frame.base - 2);
        let count = self.frames.len();
        while self.handlers.last().is_some_and(|h| h.frames > count) {
            self.handlers.pop();
        }
        if let Some(frame) = self.frames.last() {
            self.at = frame.at;
        }
    }

    pub fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(Value::Undefined)
    }

    /// Something that is no function was called. Its name is in the text of the
    /// script, right in front of the "(".
    fn fail_call<T>(&mut self, is_new: bool) -> Fallible<T> {
        let mut name = String::from("this");
        if let Some(frame) = self.frames.last() {
            let places = &frame.unit.code.places;
            let step = self.at.saturating_sub(1);
            let next = places.partition_point(|&(at, _)| (at as usize) <= step);
            let found = next.checked_sub(1).map(|found| places[found]);
            if let Some((at, place)) = found
                && (at as usize == step || !is_new)
            {
                let text = &frame.unit.source.text;
                let text = text.get(..place as usize).unwrap_or("");
                let is_part = |c: char| c.is_alphanumeric() || "_$.#".contains(c);
                let start = text.trim_end_matches(is_part).len();
                if start < text.len() {
                    name = text[start..].into();
                }
            }
        }
        let what = if is_new { "constructor" } else { "function" };
        self.type_error(&format!("{name} is not a {what}"))
    }

    /// Makes a function out of code.
    pub fn closure(&mut self, unit: u32, scope: Option<ScopeId>, home: Option<Id>) -> Value {
        let closure = Closure {
            unit,
            scope,
            home,
            fields: None,
            is_complete: false,
        };
        let prototype = self.basic(Basic::Function);
        let kind = Kind::Function(Box::new(closure));
        self.heap.new += 48;
        Value::Object(self.new_object(kind, prototype))
    }

    pub fn bind(&mut self, function: Value, this: Value, given: Vec<Value>) -> Value {
        let bound = Bound {
            function,
            this,
            given,
        };
        let prototype = self.basic(Basic::Function);
        Value::Object(self.new_object(Kind::Bound(Box::new(bound)), prototype))
    }
}
