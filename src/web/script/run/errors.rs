//! Errors that scripts can catch, and where they came from.

use super::objects::{HIDDEN, Kind};
use super::values::{Fallible, Id, Key, Value};
use super::{Basic, Engine, Unit};
use crate::script::names::words;
use alloc::format;
use alloc::string::String;

impl Engine {
    /// Throws an error.
    pub fn fail<T>(&mut self, kind: Basic, text: &str) -> Fallible<T> {
        let error = self.new_object(Kind::Error, self.basic(kind));
        let message = self.text(text);
        self.define(error, Key::Name(words::MESSAGE), message, HIDDEN);
        self.add_stack(error);
        Err(Value::Object(error))
    }

    pub fn type_error<T>(&mut self, text: &str) -> Fallible<T> {
        self.fail(Basic::TypeError, text)
    }

    /// Gives an error the functions that ran.
    pub fn add_stack(&mut self, error: Id) {
        let name = self.get_name(Value::Object(error), words::NAME);
        let name = name.map(|name| self.string(name)).unwrap_or_default();
        let message = self.object(error).table.get(Key::Name(words::MESSAGE));
        let message = message.map(|message| message.value);
        let message = message.map(|m| self.string(m)).unwrap_or_default();
        let mut text = name;
        if !message.is_empty() {
            text = format!("{text}: {message}");
        }
        text.push_str(&self.stack_text());
        let text = self.text(&text);
        self.define(error, Key::Name(words::STACK), text, HIDDEN);
    }

    fn stack_text(&mut self) -> String {
        let mut text = String::new();
        let last = self.frames.len().saturating_sub(1);
        let mut count = 0;
        for (number, frame) in self.frames.iter().enumerate().rev() {
            if frame.unit.source.is_hidden {
                continue;
            }
            let at = if number == last { self.at } else { frame.at };
            let name = String::from_utf16_lossy(self.names.text(frame.unit.code.name));
            let place = place_of(&frame.unit, at);
            text.push_str("\n    at ");
            if name.is_empty() {
                text.push_str(&place);
            } else {
                text.push_str(&format!("{name} ({place})"));
            }
            count += 1;
            if count == 10 {
                break;
            }
        }
        text
    }

    /// How an error is written for people.
    pub fn describe_error(&mut self, error: Value) -> String {
        if let Value::Object(id) = error {
            let stack = self.object(id).table.get(Key::Name(words::STACK));
            if let Some(stack) = stack.map(|stack| stack.value) {
                return self.string(stack);
            }
        }
        match self.to_text(error) {
            Ok(text) => self.string(Value::Text(text)),
            Err(_) => String::from("something that is no text"),
        }
    }
}

/// The address, line and column of a step.
pub fn place_of(unit: &Unit, at: usize) -> String {
    let places = &unit.code.places;
    let next = places.partition_point(|&(step, _)| step as usize <= at.saturating_sub(1));
    let place = match next.checked_sub(1) {
        Some(found) => places[found].1,
        None => unit.code.text.0,
    };
    let lines = &unit.source.lines;
    let line = lines.partition_point(|&start| start <= place).max(1);
    let column = place - lines.get(line - 1).copied().unwrap_or(0) + 1;
    format!("{}:{line}:{column}", unit.source.address)
}
