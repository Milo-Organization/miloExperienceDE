//! Forms on pages: what is in them, and what they send.

use super::address::Address;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::widgets::TextField;

pub struct Form {
    /// Where it sends everything.
    pub address: Address,
    /// Sends it as the content, and not as a part of the address.
    pub is_post: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The page wants this back, but it is not for people.
    Hidden,
    Text,
    /// Shows dots.
    Secret,
    Check,
    /// Only one with the same name is on.
    Radio,
    /// One of a list: its text, and what gets sent for it.
    Choice(Vec<(String, String)>),
    /// Sends the form.
    Button,
}

#[derive(Clone)]
pub struct Field {
    /// A place in `Page::forms`.
    pub form: usize,
    pub name: String,
    /// What it starts with, or the text of a button.
    pub value: String,
    /// What to type here, or what a button sends.
    pub hint: String,
    pub kind: Kind,
    pub is_on: bool,
    /// A place in the list.
    pub chosen: usize,
}

/// What someone has typed or chosen so far.
pub enum Input {
    None,
    Text(Box<TextField>),
    On(bool),
    Chosen(usize),
}

pub fn start(field: &Field) -> Input {
    match &field.kind {
        Kind::Hidden | Kind::Button => Input::None,
        Kind::Text | Kind::Secret => {
            let mut text = TextField::new(&field.value);
            text.is_secret = field.kind == Kind::Secret;
            Input::Text(Box::new(text))
        }
        Kind::Check | Kind::Radio => Input::On(field.is_on),
        Kind::Choice(_) => Input::Chosen(field.chosen),
    }
}

/// Does what a click on something that can be on or off is for.
pub fn turn(fields: &[Field], inputs: &mut [Input], place: usize) {
    let clicked = &fields[place];
    if clicked.kind == Kind::Radio {
        for (field, input) in fields.iter().zip(inputs.iter_mut()) {
            let is_other = field.kind == Kind::Radio
                && (field.form, &field.name) == (clicked.form, &clicked.name);
            if is_other {
                *input = Input::On(false);
            }
        }
        inputs[place] = Input::On(true);
    } else if let Input::On(is_on) = &mut inputs[place] {
        *is_on = !*is_on;
    }
}

/// Everything in a form, the way that servers read it. The button is the one
/// that was clicked.
pub fn answer(fields: &[Field], inputs: &[Input], form: usize, button: Option<usize>) -> String {
    let mut result = String::new();
    for (place, (field, input)) in fields.iter().zip(inputs).enumerate() {
        if field.form != form || field.name.is_empty() {
            continue;
        }
        let value = match (&field.kind, input) {
            (Kind::Button, _) if button == Some(place) => field.hint.clone(),
            (Kind::Hidden, _) => field.value.clone(),
            (_, Input::Text(text)) => {
                // Text that is too long for a field stays whole, if nobody
                // changed it.
                let is_same = text.text().eq(TextField::new(&field.value).text());
                if is_same {
                    field.value.clone()
                } else {
                    text.text().collect()
                }
            }
            (_, Input::On(true)) => field.value.clone(),
            (Kind::Choice(options), Input::Chosen(chosen)) => match options.get(*chosen) {
                Some((_, value)) => value.clone(),
                None => continue,
            },
            _ => continue,
        };
        if !result.is_empty() {
            result.push('&');
        }
        add_encoded(&mut result, &field.name);
        result.push('=');
        add_encoded(&mut result, &value);
    }
    result
}

fn add_encoded(to: &mut String, text: &str) {
    for byte in text.bytes() {
        match byte {
            b' ' => to.push('+'),
            b'*' | b'-' | b'.' | b'_' => to.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => to.push(byte.into()),
            _ => to.push_str(&format!("%{byte:02X}")),
        }
    }
}

/// The address with the content of a form in it.
pub fn with_question(address: &Address, question: &str) -> Address {
    let path = address.path.split('?').next().unwrap_or("/");
    Address {
        path: format!("{path}?{question}"),
        part: "".to_string(),
        ..address.clone()
    }
}
