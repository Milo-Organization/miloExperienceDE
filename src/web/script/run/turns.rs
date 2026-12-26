//! Runs what waits, a little at a time, so that the window never hangs.

use super::heap::MOST;
use super::promises::{After, State};
use super::values::{Fallible, Value};
use super::{Basic, Engine};
use alloc::format;

/// A script that runs longer than this gets stopped.
const LONGEST: u64 = 20_000;
/// How long a page can look at an error of such a script.
const LATER: u64 = 1000;
/// How many jumps and calls happen before something looks at the time.
const PATIENCE: u32 = 3000;

pub fn now() -> u64 {
    uno::uptime()
}

impl Engine {
    /// Is there something left to do right now?
    pub fn is_busy(&self) -> bool {
        !self.frames.is_empty() || !self.jobs.is_empty()
    }

    /// Runs jobs until there are none or the time is over.
    pub fn work(&mut self, until: u64) {
        self.pause_at = until;
        while self.is_busy() {
            self.one_job();
            if now() >= until {
                break;
            }
        }
        if !self.is_busy() {
            self.report_lost();
        }
    }

    fn one_job(&mut self) {
        let result = if self.frames.is_empty() {
            self.end_at = now() + LONGEST;
            let Some(job) = self.jobs.pop_front() else {
                return;
            };
            self.start_job(job)
        } else {
            // One that ran before and only stopped for a while.
            // One that gives others their time can go on for as long as it likes.
            self.end_at = now() + LONGEST;
            Some(self.run(0, None))
        };
        if let Some(result) = result {
            self.end_job(result);
        }
    }

    /// Runs a function while nothing else does.
    pub fn start_task(&mut self, function: Value, this: Value, given: &[Value]) {
        self.start_task_for(After::Nothing, function, this, given);
    }

    pub fn start_task_for(&mut self, after: After, function: Value, this: Value, given: &[Value]) {
        self.end_at = now() + LONGEST;
        self.after = after;
        if let Some(result) = self.begin(function, this, given) {
            self.end_job(result);
        }
    }

    fn end_job(&mut self, result: Fallible) {
        if matches!(result, Ok(Value::Hole)) {
            return;
        }
        self.is_killed = false;
        let after = core::mem::replace(&mut self.after, After::Nothing);
        match (after, result) {
            (After::Promise(promise), Ok(value)) => self.resolve(promise, value),
            (After::Promise(promise), Err(error)) => self.reject(promise, error),
            (After::Nothing, Ok(_)) => {}
            (After::Module(module), result) => self.end_module(module, result),
            (After::Nothing, Err(error)) => self.report(error),
        }
        self.stack.clear();
        self.handlers.clear();
    }

    /// Writes down an error that nothing caught.
    pub fn report(&mut self, error: Value) {
        if !self.tell_page(error, Value::Undefined) {
            let text = self.describe_error(error);
            self.messages.push(format!("Uncaught {text}"));
        }
    }

    /// Lets the page see an error. Returns whether it takes care of that.
    fn tell_page(&mut self, error: Value, promise: Value) -> bool {
        let helper = self.helper("failed");
        if !self.is_function(helper) {
            return false;
        }
        self.end_at = self.end_at.max(now() + LATER);
        let result = self.call(helper, Value::Undefined, &[error, promise]);
        self.is_killed = false;
        result.is_ok_and(|result| self.is_true(result))
    }

    /// The same for promises that failed without anything looking.
    fn report_lost(&mut self) {
        for id in core::mem::take(&mut self.lost) {
            let Some(promise) = self.promise(id) else {
                continue;
            };
            if promise.state == State::Failed && !promise.is_handled {
                let error = promise.value;
                if self.tell_page(error, Value::Object(id)) {
                    continue;
                }
                let text = self.describe_error(error);
                self.messages.push(format!("Uncaught (in promise) {text}"));
            }
        }
    }

    /// Cleans up if there is enough to do. Scripts that are called by something else, as
    /// most are, never let `look_at_time` do that, so this is for the time between tasks.
    pub fn clean(&mut self) {
        if !self.is_busy() && self.depth == 0 && self.heap.new > self.heap.limit {
            self.collect();
        }
    }

    /// Looks at the time and cleans up. Returns whether to stop for now.
    pub fn look_at_time(&mut self) -> Fallible<bool> {
        self.patience = PATIENCE;
        if self.depth == 0 && self.heap.new > self.heap.limit {
            self.collect();
        }
        if self.used + self.heap.new > MOST {
            self.is_killed = true;
            return self.fail(Basic::RangeError, "Out of memory");
        }
        let now = now();
        if now > self.end_at {
            self.is_killed = true;
            return self.fail(Basic::RangeError, "The script took too long");
        }
        Ok(self.depth == 0 && now >= self.pause_at)
    }
}
