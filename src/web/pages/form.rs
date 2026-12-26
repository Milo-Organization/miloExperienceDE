//! Forms on pages: what is in them, and what they send.

use super::address::Address;
use super::tree::{Element, Id, TOP, Tree};
use super::typed::Typed;
use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub struct Form {
    pub node: Id,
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
    /// Has several lines.
    Area,
    Check,
    /// Only one with the same name is on.
    Radio,
    /// One of a list: its text, and what gets sent for it.
    Choice(Vec<(String, String)>),
    /// Sends the form.
    Button,
    /// Puts everything back as it was.
    Reset,
    /// Something that only programs of the page would need.
    Other,
}

#[derive(Clone)]
pub struct Field {
    pub node: Id,
    /// A place in the forms of the page.
    pub form: Option<usize>,
    pub name: String,
    /// What it starts with, or what it sends.
    pub value: String,
    /// What to type here.
    pub hint: String,
    pub kind: Kind,
    pub is_on: bool,
    /// Nobody can change it, and it does not get sent.
    pub is_off: bool,
    /// A place in the list.
    pub chosen: usize,
}

/// More options than this do not get read.
const MOST_OPTIONS: usize = 1000;

/// Finds all forms and fields of a page. `owners` says which form each field is in.
pub fn collect(tree: &Tree, owners: &[(Id, Id)], base: &Address) -> (Vec<Form>, Vec<Field>) {
    let (mut forms, mut nodes, mut fields) = (Vec::new(), Vec::new(), Vec::new());
    for id in tree.inside(TOP).filter(|&id| tree.is(id, "form")) {
        let Some(element) = tree.element(id) else {
            continue;
        };
        if let Some(address) = base.join(element.get("action").unwrap_or("")) {
            let method = element.get("method").unwrap_or("");
            forms.push(Form {
                node: id,
                address,
                is_post: method.eq_ignore_ascii_case("post"),
            });
            nodes.push(id);
        }
    }
    for id in tree.inside(TOP) {
        let Some(element) = tree.element(id) else {
            continue;
        };
        let Some(kind) = kind_of(tree, id, element) else {
            continue;
        };
        // It can name its form, be in one, or have been in one that ended early.
        let named = element.get("form").map(super::tree::atom);
        let named = named.and_then(|name| {
            let mut nodes = nodes.iter().copied();
            nodes.find(|&node| tree.element(node).is_some_and(|form| form.id == name))
        });
        let around = || tree.around(id).find(|&node| tree.is(node, "form"));
        let owner = || owners.iter().find(|(field, _)| *field == id);
        let form = named
            .or_else(around)
            .or_else(|| owner().map(|(_, form)| *form));
        let form = form.and_then(|form| nodes.iter().position(|&node| node == form));
        fields.push(field(tree, id, element, kind, form));
    }
    (forms, fields)
}

/// Reads one field, wherever it is.
pub fn read(tree: &Tree, id: Id) -> Option<Field> {
    let element = tree.element(id)?;
    let kind = kind_of(tree, id, element)?;
    Some(field(tree, id, element, kind, None))
}

fn kind_of(tree: &Tree, id: Id, element: &Element) -> Option<Kind> {
    let kind = element.get("type").unwrap_or("").to_ascii_lowercase();
    if element.is("button") {
        return Some(match kind.as_str() {
            "button" => Kind::Other,
            "reset" => Kind::Reset,
            _ => Kind::Button,
        });
    }
    if element.is("textarea") {
        return Some(Kind::Area);
    }
    if element.is("select") {
        let options = tree.inside(id).filter(|&id| tree.is(id, "option"));
        let options = options.take(MOST_OPTIONS).map(|id| {
            let text = tree.text(id);
            let value = tree.element(id).and_then(|option| option.get("value"));
            let value = value.map_or_else(|| text.clone(), String::from);
            (text, value)
        });
        return Some(Kind::Choice(options.collect()));
    }
    if !element.is("input") {
        return None;
    }
    Some(match kind.as_str() {
        "hidden" => Kind::Hidden,
        "password" => Kind::Secret,
        "checkbox" => Kind::Check,
        "radio" => Kind::Radio,
        "submit" | "image" => Kind::Button,
        "reset" => Kind::Reset,
        "button" | "file" | "range" | "color" => Kind::Other,
        _ => Kind::Text,
    })
}

fn field(tree: &Tree, id: Id, element: &Element, kind: Kind, form: Option<usize>) -> Field {
    let get = |name: &str| element.get(name).map(String::from).unwrap_or_default();
    let value = match kind {
        Kind::Check | Kind::Radio if !element.has("value") => "on".to_string(),
        Kind::Area => {
            let text = tree.raw_text(id);
            text.strip_prefix('\n').unwrap_or(&text).replace('\r', "")
        }
        _ => get("value"),
    };
    let is_chosen = |id: &Id| {
        let option = tree.element(*id);
        option.is_some_and(|option| option.has("selected"))
    };
    let mut options = tree.inside(id).filter(|&id| tree.is(id, "option"));
    let is_off = element.has("disabled")
        || tree.around(id).any(|id| {
            let around = tree.element(id);
            around.is_some_and(|around| around.is("fieldset") && around.has("disabled"))
        });
    Field {
        node: id,
        form,
        name: get("name"),
        value,
        hint: get("placeholder"),
        is_on: element.has("checked"),
        is_off,
        chosen: options.position(|id| is_chosen(&id)).unwrap_or(0),
        kind,
    }
}

/// What someone has typed or chosen so far.
#[derive(Clone)]
pub enum Input {
    None,
    Text(Typed),
    On(bool),
    Chosen(usize),
}

pub fn start(field: &Field) -> Input {
    match &field.kind {
        Kind::Hidden | Kind::Button | Kind::Reset | Kind::Other => Input::None,
        Kind::Text => Input::Text(Typed::new(&field.value, false, false)),
        Kind::Secret => Input::Text(Typed::new(&field.value, true, false)),
        Kind::Area => Input::Text(Typed::new(&field.value, false, true)),
        Kind::Check | Kind::Radio => Input::On(field.is_on),
        Kind::Choice(_) => Input::Chosen(field.chosen),
    }
}

/// What someone did with the fields of a page. Those that are missing here still are
/// as the page made them.
#[derive(Default)]
pub struct Inputs(pub BTreeMap<Id, Input>);

impl Input {
    /// Is it for this kind of field? Scripts can change the kind, or turn on a field
    /// with text.
    fn fits(&self, kind: &Kind) -> bool {
        match kind {
            Kind::Hidden | Kind::Button | Kind::Reset | Kind::Other => true,
            Kind::Text | Kind::Secret | Kind::Area => matches!(self, Self::Text(_)),
            Kind::Check | Kind::Radio => matches!(self, Self::On(_)),
            Kind::Choice(_) => matches!(self, Self::Chosen(_)),
        }
    }
}

impl Inputs {
    pub fn get(&self, field: &Field) -> Cow<'_, Input> {
        match self
            .0
            .get(&field.node)
            .filter(|input| input.fits(&field.kind))
        {
            Some(input) => Cow::Borrowed(input),
            None => Cow::Owned(start(field)),
        }
    }

    pub fn get_mut(&mut self, field: &Field) -> &mut Input {
        let input = self.0.entry(field.node).or_insert(Input::None);
        if !input.fits(&field.kind) {
            *input = start(field);
        }
        input
    }

    pub fn set(&mut self, node: Id, input: Input) {
        self.0.insert(node, input);
    }

    pub fn is_on(&self, field: &Field) -> bool {
        matches!(*self.get(field), Input::On(true))
    }
}

/// Turns something on or off. Only one of several radio buttons can be on.
pub fn turn(fields: &[Field], inputs: &mut Inputs, clicked: &Field, is_on: bool) {
    if clicked.kind == Kind::Radio && is_on {
        for field in fields {
            let is_other = field.kind == Kind::Radio
                && (field.form, &field.name) == (clicked.form, &clicked.name);
            if is_other {
                inputs.set(field.node, Input::On(false));
            }
        }
    }
    inputs.set(clicked.node, Input::On(is_on));
}

/// Everything in a form: names and values. The button is the one that was clicked.
pub fn answers(
    fields: &[Field],
    inputs: &Inputs,
    form: usize,
    button: Option<Id>,
) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for field in fields {
        if field.form != Some(form) || field.name.is_empty() || field.is_off {
            continue;
        }
        let value = match (&field.kind, &*inputs.get(field)) {
            (Kind::Button, _) if button == Some(field.node) => field.value.clone(),
            (Kind::Hidden, _) => field.value.clone(),
            (_, Input::Text(typed)) => {
                let text: String = typed.text.iter().collect();
                text.replace('\n', "\r\n")
            }
            (_, Input::On(true)) => field.value.clone(),
            (Kind::Choice(options), Input::Chosen(chosen)) => match options.get(*chosen) {
                Some((_, value)) => value.clone(),
                None => continue,
            },
            _ => continue,
        };
        result.push((field.name.clone(), value));
    }
    result
}

/// Names and values, the way that servers read them.
pub fn written(answers: &[(String, String)]) -> String {
    let mut result = String::new();
    for (name, value) in answers {
        if !result.is_empty() {
            result.push('&');
        }
        add_encoded(&mut result, name);
        result.push('=');
        add_encoded(&mut result, value);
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
