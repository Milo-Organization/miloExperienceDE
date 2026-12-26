//! Promises: values that come later.

use super::generators::How;
use super::objects::{Kind, Object};
use super::values::{Id, Value};
use super::{Basic, Engine};
use crate::script::names::words;
use alloc::boxed::Box;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Waiting,
    Done,
    Failed,
}

pub struct Promise {
    pub state: State,
    pub value: Value,
    /// It already follows another one, or has its value.
    pub is_decided: bool,
    /// Something looks at its error.
    pub is_handled: bool,
    waiting: Vec<Goal>,
}

/// What happens when a promise has its value.
#[derive(Clone, Copy)]
pub enum Goal {
    /// Two functions for the value and for an error, and the promise for their result.
    Call(Value, Value, Option<Id>),
    /// A function that goes on.
    Resume(Id),
    /// Another promise that gets the same.
    Follow(Id),
}

/// Something that runs as soon as nothing else does.
pub enum Job {
    React(Goal, Value, bool),
    /// A promise that follows something with a "then".
    Adopt(Id, Value, Value),
    Call(Value),
}

/// Who gets the result of what runs.
pub enum After {
    Nothing,
    Promise(Id),
    /// The module that ran.
    Module(u32),
}

impl Promise {
    pub const fn new() -> Self {
        Self {
            state: State::Waiting,
            value: Value::Undefined,
            is_decided: false,
            is_handled: false,
            waiting: Vec::new(),
        }
    }

    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        add(self.value);
        self.waiting.iter().for_each(|goal| goal.roots(add));
    }
}

impl Goal {
    fn roots(&self, add: &mut dyn FnMut(Value)) {
        match *self {
            Self::Call(done, failed, next) => {
                add(done);
                add(failed);
                next.into_iter().for_each(|id| add(Value::Object(id)));
            }
            Self::Resume(id) | Self::Follow(id) => add(Value::Object(id)),
        }
    }
}

impl Job {
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        match self {
            Self::React(goal, value, _) => {
                goal.roots(add);
                add(*value);
            }
            Self::Adopt(promise, one, two) => {
                add(Value::Object(*promise));
                add(*one);
                add(*two);
            }
            Self::Call(function) => add(*function),
        }
    }
}

impl After {
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        if let Self::Promise(id) = self {
            add(Value::Object(*id));
        }
    }
}

impl Engine {
    pub fn new_promise(&mut self) -> Id {
        let prototype = Some(self.basic(Basic::Promise));
        let kind = Kind::Promise(Box::new(Promise::new()));
        self.heap.add_object(Object::new(kind, prototype))
    }

    pub fn promise(&mut self, id: Id) -> Option<&mut Promise> {
        match &mut self.object_mut(id).kind {
            Kind::Promise(promise) => Some(promise),
            _ => None,
        }
    }

    /// Gives a promise its value, or lets it follow another one.
    pub fn resolve(&mut self, id: Id, value: Value) {
        if let Value::Object(other) = value {
            if other == id {
                let result = self.type_error::<()>("Chaining cycle detected for promise");
                if let Err(error) = result {
                    self.reject(id, error);
                }
                return;
            }
            match self.get_name(value, words::THEN) {
                Ok(then) if self.is_function(then) => {
                    if let Some(promise) = self.promise(id) {
                        promise.is_decided = true;
                    }
                    self.jobs.push_back(Job::Adopt(id, value, then));
                    return;
                }
                Ok(_) => {}
                Err(error) => return self.reject(id, error),
            }
        }
        self.settle(id, State::Done, value);
    }

    pub fn reject(&mut self, id: Id, error: Value) {
        self.settle(id, State::Failed, error);
    }

    fn settle(&mut self, id: Id, state: State, value: Value) {
        let Some(promise) = self.promise(id) else {
            return;
        };
        if promise.state != State::Waiting {
            return;
        }
        (promise.state, promise.value, promise.is_decided) = (state, value, true);
        let waiting = core::mem::take(&mut promise.waiting);
        if waiting.is_empty() && state == State::Failed && !promise.is_handled {
            self.lost.push(id);
        }
        for goal in waiting {
            self.jobs
                .push_back(Job::React(goal, value, state == State::Failed));
        }
    }

    /// Does something once a promise has its value.
    pub fn when(&mut self, id: Id, goal: Goal) {
        let Some(promise) = self.promise(id) else {
            return;
        };
        promise.is_handled = true;
        if promise.state == State::Waiting {
            promise.waiting.push(goal);
            return;
        }
        let (value, is_failed) = (promise.value, promise.state == State::Failed);
        self.jobs.push_back(Job::React(goal, value, is_failed));
    }

    /// A promise for any value. One that is a promise already stays that.
    pub fn promise_for(&mut self, value: Value) -> Id {
        if let Value::Object(id) = value
            && matches!(self.object(id).kind, Kind::Promise(_))
        {
            return id;
        }
        let id = self.new_promise();
        self.resolve(id, value);
        id
    }

    /// The function that runs waits for a value. Returns what its caller gets, if
    /// that still waits for something.
    pub fn wait_for(&mut self, value: Value) -> Option<Value> {
        let frame = self.frames.last_mut()?;
        let was_loose = core::mem::replace(&mut frame.is_loose, true);
        let result = frame.promise;
        let id = self.put_away(true, false)?;
        let promise = self.promise_for(value);
        self.when(promise, Goal::Resume(id));
        if was_loose {
            return None;
        }
        result.map(Value::Object)
    }

    /// Starts a job. Returns its result, unless something has to run for it.
    pub fn start_job(&mut self, job: Job) -> Option<Result<Value, Value>> {
        self.after = After::Nothing;
        match job {
            Job::React(Goal::Call(done, failed, next), value, is_failed) => {
                let function = if is_failed { failed } else { done };
                if let Some(next) = next {
                    self.after = After::Promise(next);
                }
                if !self.is_function(function) {
                    return Some(if is_failed { Err(value) } else { Ok(value) });
                }
                self.begin(function, Value::Undefined, &[value])
            }
            Job::React(Goal::Follow(id), value, is_failed) => {
                let state = if is_failed {
                    State::Failed
                } else {
                    State::Done
                };
                self.settle(id, state, value);
                None
            }
            Job::React(Goal::Resume(id), value, is_failed) => {
                let how = if is_failed { How::Throw } else { How::Next };
                match self.resume(Value::Object(id), how, value) {
                    Ok(_) => Some(self.run(0, None)),
                    Err(error) if !self.frames.is_empty() => Some(self.run(0, Some(error))),
                    Err(error) => Some(Err(error)),
                }
            }
            Job::Adopt(id, value, then) => {
                if let Value::Object(other) = value
                    && self.is_plain_promise(other, then)
                {
                    self.when(other, Goal::Follow(id));
                    return None;
                }
                // The next one that decides is the other thing.
                if let Some(promise) = self.promise(id) {
                    promise.is_decided = false;
                }
                let (resolve, reject) = self.resolvers(id);
                let result = self.call(then, value, &[resolve, reject]);
                if let Err(error) = result
                    && self.promise(id).is_some_and(|promise| !promise.is_decided)
                {
                    self.reject(id, error);
                }
                None
            }
            Job::Call(function) => self.begin(function, Value::Undefined, &[]),
        }
    }

    fn is_plain_promise(&self, id: Id, then: Value) -> bool {
        let known = self.helpers.get("then").and_then(|then| then.object());
        matches!(self.object(id).kind, Kind::Promise(_)) && then.object() == known
    }

    /// Calls a function while nothing else runs, so that it can also stop for a while.
    pub fn begin(
        &mut self,
        function: Value,
        this: Value,
        given: &[Value],
    ) -> Option<Result<Value, Value>> {
        self.stack.push(this);
        self.stack.push(function);
        self.stack.extend_from_slice(given);
        Some(match self.enter(given.len(), Value::Undefined) {
            Ok(true) => self.run(0, None),
            Ok(false) => Ok(self.pop()),
            Err(error) if !self.frames.is_empty() => self.run(0, Some(error)),
            Err(error) => Err(error),
        })
    }
}
