//! The parts of "Promise" that scripts cannot do.

use crate::script::run::Engine;
use crate::script::run::objects::{Call, Kind};
use crate::script::run::promises::{Goal, Job};
use crate::script::run::values::{Fallible, Id, Value};
use alloc::vec::Vec;

impl Engine {
    pub(super) fn install_promises(&mut self) {
        let list: [(&'static str, i32, super::NativeFunction); 3] = [
            ("then", 2, then),
            ("resolve", 1, resolve),
            ("reject", 1, reject),
        ];
        for (name, length, function) in list {
            let function = self.function(name, length, function);
            self.helpers.insert(name, function);
        }
        self.methods(self.global, &[("queueMicrotask", 1, queue)]);
    }

    /// The two functions that decide about a promise. Only the first call counts.
    pub fn resolvers(&mut self, promise: Id) -> (Value, Value) {
        let promise = Value::Object(promise);
        let (resolve, reject) = (self.helper("resolve"), self.helper("reject"));
        (
            self.bind(resolve, promise, Vec::new()),
            self.bind(reject, promise, Vec::new()),
        )
    }

    /// The promise that a function decides about, if nothing did that before.
    fn undecided(&mut self, call: Call) -> Option<Id> {
        let id = call.this.object()?;
        let promise = self.promise(id)?;
        let was_decided = core::mem::replace(&mut promise.is_decided, true);
        (!was_decided).then_some(id)
    }
}

fn resolve(engine: &mut Engine, call: Call) -> Fallible {
    if let Some(id) = engine.undecided(call) {
        engine.resolve(id, call.get(engine, 0));
    }
    Ok(Value::Undefined)
}

fn reject(engine: &mut Engine, call: Call) -> Fallible {
    if let Some(id) = engine.undecided(call) {
        engine.reject(id, call.get(engine, 0));
    }
    Ok(Value::Undefined)
}

fn then(engine: &mut Engine, call: Call) -> Fallible {
    let (Value::Object(id), Kind::Promise(_)) = (call.this, engine.kind(call.this)) else {
        return engine.type_error("Method Promise.prototype.then called on incompatible receiver");
    };
    let next = engine.new_promise();
    engine.object_mut(next).prototype = engine.object(id).prototype;
    let goal = Goal::Call(call.get(engine, 0), call.get(engine, 1), Some(next));
    engine.when(id, goal);
    Ok(Value::Object(next))
}

fn queue(engine: &mut Engine, call: Call) -> Fallible {
    let function = call.get(engine, 0);
    if !engine.is_function(function) {
        return engine.type_error("queueMicrotask needs a function");
    }
    engine.jobs.push_back(Job::Call(function));
    Ok(Value::Undefined)
}
