//! Things that happened, which scripts hear about one after the other.

use super::Scripts;
use super::loader::Reply;
use crate::pages::tree::Id;
use crate::script::run::Engine;
use crate::script::run::values::Value;
use alloc::string::String;
use alloc::vec::Vec;

/// Something that belongs to an event.
pub enum Given {
    Number(i32),
    Text(String),
    Node(Option<Id>),
}

pub enum Task {
    /// The kind, the node that it is about, and more about it.
    Event(&'static str, Option<Id>, Vec<Given>),
    /// What a server said to a request, or why it did not.
    Answer(i32, Result<Reply, String>),
}

impl Task {
    pub fn event(kind: &'static str, node: Option<Id>) -> Self {
        Self::Event(kind, node, Vec::new())
    }

    /// Did someone do that on purpose?
    pub fn is_act(&self) -> bool {
        matches!(self, Self::Event("down" | "click" | "key", ..))
    }

    /// Becomes the next task of the same kind, if nobody needs to know both.
    pub fn take_over(&mut self, next: &Self) -> bool {
        let (Self::Event(kind, node, given), Self::Event(next_kind, next_node, next_given)) =
            (self, next)
        else {
            return false;
        };
        if kind != next_kind || !matches!(*kind, "move" | "scroll" | "resize") {
            return false;
        }
        *node = *next_node;
        *given = next_given
            .iter()
            .map(|given| match given {
                Given::Number(number) => Given::Number(*number),
                Given::Text(text) => Given::Text(text.clone()),
                Given::Node(node) => Given::Node(*node),
            })
            .collect();
        true
    }
}

fn value(engine: &mut Engine, given: &Given) -> Value {
    match given {
        Given::Number(number) => Value::Int(*number),
        Given::Text(text) => engine.text(text),
        Given::Node(node) => engine.node(*node),
    }
}

impl Scripts {
    pub(super) fn start_task(&mut self, task: Task) {
        let engine = &mut *self.engine;
        let (helper, values) = match task {
            Task::Event(kind, node, given) => {
                let mut values = Vec::from([engine.text(kind), engine.node(node)]);
                values.extend(given.iter().map(|given| value(engine, given)));
                (engine.helper("event"), values)
            }
            Task::Answer(id, reply) => (engine.helper("answer"), answer(engine, id, reply)),
        };
        engine.start_task(helper, Value::Undefined, &values);
    }

    /// Tells a script about an answer that it stopped for.
    pub(super) fn answer_now(&mut self, id: i32, reply: Result<Reply, String>) {
        let engine = &mut *self.engine;
        let helper = engine.helper("answer");
        let values = answer(engine, id, reply);
        if let Err(error) = engine.call(helper, Value::Undefined, &values) {
            engine.report(error);
        }
    }
}

fn answer(engine: &mut Engine, id: i32, reply: Result<Reply, String>) -> Vec<Value> {
    let mut values = Vec::from([Value::Int(id)]);
    match reply {
        Ok(reply) => {
            let headers = reply.headers.iter().flat_map(|(name, value)| [name, value]);
            let headers = headers.map(|text| engine.text(text)).collect();
            values.extend([
                Value::Int(reply.status),
                engine.text(&reply.says),
                engine.text(&reply.address),
                engine.list(headers),
                engine.new_byte_list(reply.bytes),
            ]);
        }
        Err(problem) => values.extend([Value::Null, engine.text(&problem)]),
    }
    values
}
