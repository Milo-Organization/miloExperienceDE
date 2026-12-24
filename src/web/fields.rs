//! Finds the forms on a page, and what is in them.

use super::build::{Builder, is_hidden, is_one_of};
use super::form::{Field, Form, Kind};
use super::html::{Tag, words};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// More options than this do not get read.
const MOST_OPTIONS: usize = 1000;
/// The longest text of a button or an option, in characters.
const LONGEST: usize = 60;

/// A field that has text between its tags, which comes later.
pub struct Taking {
    field: Field,
    is_shown: bool,
    /// The value of the option is its text.
    needs_value: bool,
}

/// One line that is not too long.
fn short(text: &str) -> String {
    let text = words(text).join(" ");
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => text[..end].to_string() + "…",
        None => text,
    }
}

impl<'a> Builder<'a> {
    fn new_field(&self, tag: &Tag, kind: Kind) -> Option<Field> {
        let get = |name| {
            tag.get(name)
                .map_or(String::new(), |text| text.into_owned())
        };
        // Fields that are off do not get sent. Without a form, only the programs
        // of the page would know what to do.
        if tag.get("disabled").is_some() {
            return None;
        }
        let hints = ["placeholder", "aria-label", "title"];
        Some(Field {
            form: self.form?,
            name: get("name"),
            value: get("value"),
            hint: hints
                .map(get)
                .into_iter()
                .find(|h| !h.is_empty())
                .unwrap_or_default(),
            kind,
            is_on: tag.get("checked").is_some(),
            chosen: 0,
        })
    }

    pub fn open_form(&mut self, tag: &Tag) {
        let action = tag.get("action").unwrap_or_default();
        self.form = self.base.join(&action).map(|address| {
            let method = tag.get("method").unwrap_or_default();
            self.page.forms.push(Form {
                address,
                is_post: method.eq_ignore_ascii_case("post"),
            });
            self.page.forms.len() - 1
        });
    }

    /// A tag that has everything about a field in it.
    pub fn add_input(&mut self, tag: &Tag) {
        let kind = tag.get("type").unwrap_or_default().to_ascii_lowercase();
        let kind = match kind.as_str() {
            "hidden" => Kind::Hidden,
            "password" => Kind::Secret,
            "checkbox" => Kind::Check,
            "radio" => Kind::Radio,
            "submit" | "image" => Kind::Button,
            "button" | "reset" | "file" => return,
            _ => Kind::Text,
        };
        let is_shown = !self.state.is_hidden && !is_hidden(tag) && kind != Kind::Hidden;
        let Some(mut field) = self.new_field(tag, kind) else {
            return;
        };
        match field.kind {
            Kind::Button => {
                field.hint = field.value.clone();
                let alt = tag.get("alt").unwrap_or_default();
                if field.value.is_empty() && !alt.is_empty() {
                    field.value = alt.into_owned();
                }
            }
            Kind::Check | Kind::Radio if tag.get("value").is_none() => {
                field.value = "on".to_string();
            }
            _ => {}
        }
        self.add_field(field, is_shown);
    }

    /// Starts a field that has text between its tags. Returns whether it is one.
    pub fn open_field(&mut self, tag: &Tag) -> bool {
        let is = |name: &str| tag.name.eq_ignore_ascii_case(name);
        if is("option") {
            self.add_option(tag);
            return true;
        }
        let kind = match () {
            () if is("select") => Kind::Choice(Vec::new()),
            () if is("textarea") => Kind::Text,
            () if is("button") => {
                let kind = tag.get("type").unwrap_or_default();
                // The others only start programs.
                if kind.eq_ignore_ascii_case("button") || kind.eq_ignore_ascii_case("reset") {
                    return false;
                }
                Kind::Button
            }
            () => return false,
        };
        self.end_field();
        let is_shown = !self.state.is_hidden && !is_hidden(tag);
        let is_button = kind == Kind::Button;
        if let Some(mut field) = self.new_field(tag, kind) {
            if is_button {
                // The text of the page comes first, and this is only for icons.
                (field.value, field.hint) = (String::new(), field.value);
                let names = ["aria-label", "title"];
                let name = names.iter().find_map(|name| tag.get(name));
                self.button_name = name.map_or(String::new(), |name| name.into_owned());
            }
            self.taking = Some(Taking {
                field,
                is_shown,
                needs_value: false,
            });
        }
        false
    }

    fn add_option(&mut self, tag: &Tag) {
        self.end_option();
        let Some(taking) = &mut self.taking else {
            return;
        };
        let Kind::Choice(options) = &mut taking.field.kind else {
            return;
        };
        if options.len() >= MOST_OPTIONS {
            return;
        }
        if tag.get("selected").is_some() {
            taking.field.chosen = options.len();
        }
        let value = tag.get("value");
        taking.needs_value = value.is_none();
        let value = value.unwrap_or_default().into_owned();
        options.push((String::new(), value));
    }

    fn end_option(&mut self) {
        if let Some(taking) = &mut self.taking
            && let Kind::Choice(options) = &mut taking.field.kind
            && let Some((text, value)) = options.last_mut()
        {
            if core::mem::take(&mut taking.needs_value) {
                *value = words(text).join(" ");
            }
            *text = short(text);
        }
    }

    /// Text between the tags of a field. Returns whether it belongs to one.
    pub fn take_text(&mut self, text: &str) -> bool {
        let is_hidden = self.state.is_hidden;
        let Some(taking) = &mut self.taking else {
            return false;
        };
        match &mut taking.field.kind {
            Kind::Choice(options) => {
                if let Some((to, _)) = options.last_mut() {
                    to.push_str(text);
                }
            }
            Kind::Button if is_hidden && taking.is_shown => {}
            _ => taking.field.value.push_str(text),
        }
        true
    }

    pub fn end_field(&mut self) {
        self.end_option();
        let Some(Taking {
            mut field,
            is_shown,
            ..
        }) = self.taking.take()
        else {
            return;
        };
        if field.kind == Kind::Button {
            field.value = short(&field.value);
            if field.value.is_empty() {
                field.value = short(&core::mem::take(&mut self.button_name));
            }
        }
        self.add_field(field, is_shown);
    }

    fn add_field(&mut self, mut field: Field, is_shown: bool) {
        if field.kind == Kind::Button && field.value.is_empty() {
            field.value = "Send".to_string();
        }
        self.page.fields.push(field);
        if is_shown {
            self.push_field(self.page.fields.len() - 1);
        }
    }

    /// Ends what a closing tag is for.
    pub fn close_field(&mut self, name: &str) {
        if is_one_of(name, &["button", "select", "textarea"]) {
            self.end_field();
        } else if name.eq_ignore_ascii_case("form") {
            self.end_field();
            self.form = None;
        }
    }
}
