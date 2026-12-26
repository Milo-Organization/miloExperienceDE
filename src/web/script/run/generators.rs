//! Functions that stop in the middle and go on later.

use super::calls::Frame;
use super::objects::Kind;
use super::values::{Fallible, Id, Key, ScopeId, Value};
use super::{Basic, Engine, Handler};
use crate::script::names::words;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// How a function goes on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Next,
    Throw,
    Return,
}

/// A function that does not run at the moment.
pub enum Generator {
    /// Before its first line, or in the middle.
    Waiting(Box<Saved>, bool),
    Running,
    Done,
}

pub struct Saved {
    frame: Frame,
    stack: Vec<Value>,
    handlers: Vec<Handler>,
    /// It wants the value that comes, and does not look at how.
    is_await: bool,
}

impl Generator {
    pub fn scope(&self) -> Vec<ScopeId> {
        let Self::Waiting(saved, _) = self else {
            return Vec::new();
        };
        let handlers = saved.handlers.iter().filter_map(|handler| handler.scope);
        saved.frame.scope.into_iter().chain(handlers).collect()
    }

    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        if let Self::Waiting(saved, _) = self {
            saved.stack.iter().for_each(|&value| add(value));
            add(saved.frame.new_target);
            if let Some(promise) = saved.frame.promise {
                add(Value::Object(promise));
            }
        }
    }
}

impl Engine {
    /// Takes the innermost function off the stack, into an object.
    pub fn put_away(&mut self, is_await: bool, is_fresh: bool) -> Option<Id> {
        let mut frame = self.frames.pop()?;
        frame.at = self.at;
        let id = match frame.generator {
            Some(id) => id,
            None => {
                let prototype = self.basic(Basic::Generator);
                self.new_object(Kind::Plain, prototype)
            }
        };
        frame.generator = Some(id);
        let start = frame.base - 2;
        let stack = self.stack.split_off(start);
        let count = self.frames.len();
        let first = self
            .handlers
            .partition_point(|handler| handler.frames <= count);
        let mut handlers = self.handlers.split_off(first);
        for handler in &mut handlers {
            handler.height -= start;
        }
        self.heap.new += 200 + stack.len() * 16;
        if let Some(frame) = self.frames.last() {
            self.at = frame.at;
        }
        let saved = Saved {
            frame,
            stack,
            handlers,
            is_await,
        };
        self.object_mut(id).kind =
            Kind::Generator(Box::new(Generator::Waiting(Box::new(saved), is_fresh)));
        Some(id)
    }

    /// Goes on with a function. Returns whether something has to run now.
    pub fn resume(&mut self, generator: Value, how: How, value: Value) -> Fallible<bool> {
        let state = match generator {
            Value::Object(id) => match &mut self.object_mut(id).kind {
                Kind::Generator(state) => {
                    let old = core::mem::replace(&mut **state, Generator::Running);
                    Some((id, old))
                }
                _ => None,
            },
            _ => None,
        };
        let Some((id, state)) = state else {
            return self.type_error("next method called on incompatible receiver");
        };
        let (saved, is_fresh) = match state {
            Generator::Waiting(saved, is_fresh) => (*saved, is_fresh),
            Generator::Running => return self.type_error("Generator is already running"),
            Generator::Done => {
                self.set_state(id, Generator::Done);
                return self.end_early(how, value);
            }
        };
        if is_fresh && how != How::Next {
            self.set_state(id, Generator::Done);
            return self.end_early(how, value);
        }
        if let Some(frame) = self.frames.last_mut() {
            frame.at = self.at;
        }
        let start = self.stack.len();
        self.stack.extend(saved.stack);
        let count = self.frames.len() + 1;
        for mut handler in saved.handlers {
            handler.height += start;
            handler.frames = count;
            self.handlers.push(handler);
        }
        let mut frame = saved.frame;
        frame.base = start + 2;
        self.at = frame.at;
        self.frames.push(frame);
        if !is_fresh {
            if saved.is_await && how == How::Throw {
                return Err(value);
            }
            self.stack.push(value);
            if !saved.is_await {
                // The next step looks at this.
                self.stack.push(Value::Int(how as i32));
            }
        }
        Ok(true)
    }

    fn set_state(&mut self, id: Id, state: Generator) {
        if let Kind::Generator(old) = &mut self.object_mut(id).kind {
            **old = state;
        }
    }

    fn end_early(&mut self, how: How, value: Value) -> Fallible<bool> {
        let value = match how {
            How::Next => Value::Undefined,
            How::Return => value,
            How::Throw => return Err(value),
        };
        let answer = self.answer(value, true);
        self.stack.push(answer);
        Ok(false)
    }

    pub fn finish_generator(&mut self, id: Id, value: Value) -> Value {
        self.set_state(id, Generator::Done);
        self.answer(value, true)
    }

    /// `{value, done}`
    pub fn answer(&mut self, value: Value, is_done: bool) -> Value {
        let id = self.plain();
        let table = &mut self.object_mut(id).table;
        table.add(Key::Name(words::VALUE), value, super::objects::NORMAL);
        table.add(
            Key::Name(words::DONE),
            Value::Bool(is_done),
            super::objects::NORMAL,
        );
        Value::Object(id)
    }

    /// The function stops before its first line. Returns what its caller gets.
    pub fn start_generator(&mut self) -> Fallible {
        let Some(frame) = self.frames.last() else {
            return Ok(Value::Undefined);
        };
        let is_async = frame.unit.code.is_async;
        let function = self.stack[frame.base - 1];
        let prototype = self.prototype_for(function, Basic::Generator)?;
        let Some(id) = self.put_away(false, true) else {
            return Ok(Value::Undefined);
        };
        self.object_mut(id).prototype = Some(prototype);
        let generator = Value::Object(id);
        if !is_async {
            return Ok(generator);
        }
        self.object_mut(id).prototype = Some(self.basic(Basic::Generator));
        let helper = self.helper("asyncGenerator");
        self.call(
            helper,
            Value::Undefined,
            &[generator, Value::Object(prototype)],
        )
    }
}
