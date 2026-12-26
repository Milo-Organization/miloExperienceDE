//! What is in the fields of forms.

use super::Tool;
use crate::pages::form::{self, Field, Input, Kind};
use crate::pages::tree::{Id, atom};
use crate::pages::typed::Typed;
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("value", 0, value),
    ("setValue", 1, set_value),
    ("isOn", 0, is_on),
    ("setOn", 1, set_on),
    ("chosen", 0, chosen),
    ("setChosen", 1, set_chosen),
    ("cursor", 0, cursor),
    ("setCursor", 2, set_cursor),
    ("forget", 0, forget),
    ("formOf", 0, form_of),
    ("fieldsOf", 0, fields_of),
    ("answers", 1, answers),
    ("target", 0, target),
];

impl super::Page {
    /// What is known about a field, on the page or not.
    fn field(&self, id: Id) -> Option<Field> {
        form::read(self.tree(), id)
    }
}

impl Engine {
    fn field_of(&mut self, call: Call) -> Fallible<Option<Field>> {
        let id = self.node_of(call.this)?;
        Ok(self.page.field(id))
    }

    /// Fields look different with something else in them.
    fn field_changed(&mut self) {
        self.page.view.update_states();
        self.page.view.is_dirty = true;
    }
}

fn value(engine: &mut Engine, call: Call) -> Fallible {
    let Some(field) = engine.field_of(call)? else {
        return Ok(Value::Undefined);
    };
    let input = engine.page.view.inputs.get(&field);
    let text: String = match (&field.kind, &*input) {
        (_, Input::Text(typed)) => typed.text.iter().collect(),
        (Kind::Choice(options), Input::Chosen(chosen)) => {
            let option = options.get(*chosen);
            option.map_or(String::new(), |(_, value)| value.clone())
        }
        _ => field.value,
    };
    Ok(engine.text(&text))
}

fn set_value(engine: &mut Engine, call: Call) -> Fallible {
    let text = match call.get(engine, 0) {
        Value::Null => String::new(),
        value => engine.to_string(value)?,
    };
    let Some(field) = engine.field_of(call)? else {
        return Ok(Value::Undefined);
    };
    let inputs = &mut engine.page.view.inputs;
    let input = match &field.kind {
        Kind::Text | Kind::Secret | Kind::Area => {
            let text = text.replace('\r', "");
            if let Input::Text(old) = &*inputs.get(&field)
                && old.text.iter().copied().eq(text.chars())
            {
                return Ok(Value::Undefined);
            }
            let is_secret = field.kind == Kind::Secret;
            Input::Text(Typed::new(&text, is_secret, field.kind == Kind::Area))
        }
        Kind::Choice(options) => {
            let place = options.iter().position(|(_, value)| *value == text);
            Input::Chosen(place.unwrap_or(usize::MAX))
        }
        _ => {
            let name = atom("value");
            engine.change_attribute(field.node, name, Some(&text));
            return Ok(Value::Undefined);
        }
    };
    inputs.set(field.node, input);
    engine.field_changed();
    Ok(Value::Undefined)
}

fn is_on(engine: &mut Engine, call: Call) -> Fallible {
    let field = engine.field_of(call)?;
    let is_on = field.is_some_and(|field| engine.page.view.inputs.is_on(&field));
    Ok(is_on.into())
}

/// Turns a field on or off. Others like it go off if only one can be on.
fn set_on(engine: &mut Engine, call: Call) -> Fallible {
    let wanted = engine.is_true(call.get(engine, 0));
    let id = engine.node_of(call.this)?;
    let view = &mut engine.page.view;
    // Only fields on the page have others next to them.
    view.notice();
    let on_page = view
        .document
        .as_ref()
        .and_then(|document| document.field(id));
    match on_page.filter(|field| matches!(field.kind, Kind::Check | Kind::Radio)) {
        Some(field) => {
            let fields = view
                .document
                .as_ref()
                .map_or(&[][..], |document| &document.fields);
            form::turn(fields, &mut view.inputs, field, wanted);
        }
        // It may turn into a box later. Until then, its text counts.
        None => {
            let is_new = !matches!(view.inputs.0.get(&id), Some(Input::Text(_)));
            if is_new {
                view.inputs.set(id, Input::On(wanted));
            }
        }
    }
    engine.field_changed();
    Ok(Value::Undefined)
}

/// Which option of a list is chosen, or -1.
fn chosen(engine: &mut Engine, call: Call) -> Fallible {
    let Some(field) = engine.field_of(call)? else {
        return Ok(Value::Int(-1));
    };
    let count = match &field.kind {
        Kind::Choice(options) => options.len(),
        _ => 0,
    };
    Ok(match *engine.page.view.inputs.get(&field) {
        Input::Chosen(chosen) if chosen < count => Value::count(chosen),
        _ => Value::Int(-1),
    })
}

fn set_chosen(engine: &mut Engine, call: Call) -> Fallible {
    let place = engine.to_number(call.get(engine, 0))?;
    let id = engine.node_of(call.this)?;
    let place = if place < 0.0 {
        usize::MAX
    } else {
        place as usize
    };
    engine.page.view.inputs.set(id, Input::Chosen(place));
    engine.field_changed();
    Ok(Value::Undefined)
}

/// Where the marked part of a field starts and ends, or null. The cursor is at one of
/// them. Counts the way that scripts do.
fn cursor(engine: &mut Engine, call: Call) -> Fallible {
    let Some(field) = engine.field_of(call)? else {
        return Ok(Value::Null);
    };
    let ends = match &*engine.page.view.inputs.get(&field) {
        Input::Text(typed) => {
            let marked = typed.marked();
            [marked.start, marked.end].map(|end| {
                let before = typed.text[..end].iter();
                Value::count(before.map(|c| c.len_utf16()).sum())
            })
        }
        _ => return Ok(Value::Null),
    };
    Ok(engine.list(ends.into()))
}

/// How many letters come before a place that a script counted.
fn letters_before(text: &[char], place: f64) -> usize {
    let mut left = place.max(0.0) as usize;
    let letters = text.iter().take_while(|c| {
        let fits = left >= c.len_utf16();
        left = left.saturating_sub(c.len_utf16());
        fits
    });
    letters.count()
}

/// setCursor(start, end): marks what is between these.
fn set_cursor(engine: &mut Engine, call: Call) -> Fallible {
    let start = engine.to_number(call.get(engine, 0))?;
    let end = engine.to_number(call.get(engine, 1))?;
    let Some(field) = engine.field_of(call)? else {
        return Ok(Value::Undefined);
    };
    if let Input::Text(typed) = engine.page.view.inputs.get_mut(&field) {
        let ends = [start, end].map(|end| letters_before(&typed.text, end));
        typed.mark(ends[0], ends[1]);
        engine.page.view.is_dirty = true;
    }
    Ok(Value::Undefined)
}

/// The field is as the page made it again.
fn forget(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.inputs.0.remove(&id);
    engine.field_changed();
    Ok(Value::Undefined)
}

/// The form that a field belongs to.
fn form_of(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.notice();
    let document = engine.page.document();
    let form = document.field(id).and_then(|field| field.form);
    let form = match form {
        Some(form) => Some(document.forms[form].node),
        None => {
            let tree = &document.tree;
            tree.around(id).skip(1).find(|&id| tree.is(id, "form"))
        }
    };
    Ok(engine.node(form))
}

/// All fields of a form, in the order of the page.
fn fields_of(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.view.notice();
    let document = engine.page.document();
    let place = document.forms.iter().position(|form| form.node == id);
    let tree = &document.tree;
    let is_image = |id: Id| {
        tree.element(id)
            .is_some_and(|e| e.get("type") == Some("image"))
    };
    let nodes: Vec<Id> = match place {
        Some(place) => {
            let fields = document.fields.iter();
            let fields = fields.filter(|field| field.form == Some(place) && !is_image(field.node));
            fields.map(|field| field.node).collect()
        }
        None => {
            let nodes = tree.inside(id);
            nodes.filter(|&id| form::read(tree, id).is_some()).collect()
        }
    };
    Ok(engine.node_list(nodes))
}

/// answers(button): what a form would send, as a list of names and values.
fn answers(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let button = engine.node_in(call.get(engine, 0));
    engine.page.view.notice();
    let document = engine.page.document();
    let inputs = &engine.page.view.inputs;
    let place = document.forms.iter().position(|form| form.node == id);
    let answers = match place {
        Some(place) => form::answers(&document.fields, inputs, place, button),
        None => {
            // One that is not on the page has only what is in it.
            let tree = &document.tree;
            let fields = tree.inside(id).filter_map(|id| form::read(tree, id));
            let fields: Vec<Field> = fields
                .map(|field| Field {
                    form: Some(0),
                    ..field
                })
                .collect();
            form::answers(&fields, inputs, 0, button)
        }
    };
    let parts = answers.iter().flat_map(|(name, value)| [name, value]);
    let parts = parts.map(|part| engine.text(part)).collect();
    Ok(engine.list(parts))
}

/// Where a form sends everything.
fn target(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let document = engine.page.document();
    let action = document
        .tree
        .element(id)
        .and_then(|form| form.get("action"));
    let address = match action.filter(|action| !action.is_empty()) {
        Some(action) => document.base.join(action),
        None => Some(engine.page.view.address.clone()),
    };
    Ok(engine.text(&address.map_or(String::new(), |address| address.to_string())))
}
