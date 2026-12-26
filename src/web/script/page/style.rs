//! The styles that scripts give to elements themselves, which are the lines of
//! their "style" attributes.

use super::Tool;
use super::lists::Special;
use crate::css::names::Property;
use crate::pages::tree::Id;
use crate::script::names::words;
use crate::script::run::Engine;
use crate::script::run::objects::{Call, Kind};
use crate::script::run::values::{Fallible, Key, Value};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("setRules", 1, set_rules),
    ("adoptSheets", 1, adopt_sheets),
    ("getLine", 1, get_line),
    ("linePriority", 1, line_priority),
    ("setLine", 3, set_line),
    ("removeLine", 1, remove_line),
    ("styleText", 0, style_text),
    ("setStyleText", 1, set_style_text),
    ("lineName", 1, name_of_line),
    ("knowsLine", 2, knows_line),
];

/// Properties that change nothing here, but that scripts look for.
const OTHERS: &[&str] = &[
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-iteration-count",
    "animation-play-state",
    "animation-timing-function",
    "backface-visibility",
    "background-attachment",
    "background-blend-mode",
    "background-origin",
    "border-image",
    "break-after",
    "break-before",
    "break-inside",
    "caption-side",
    "caret-color",
    "contain",
    "container",
    "container-name",
    "container-type",
    "content-visibility",
    "counter-increment",
    "counter-reset",
    "cursor",
    "direction",
    "empty-cells",
    "fill-opacity",
    "fill-rule",
    "filter",
    "font-display",
    "font-feature-settings",
    "font-kerning",
    "font-size-adjust",
    "font-stretch",
    "font-variant",
    "font-variation-settings",
    "hyphens",
    "image-rendering",
    "isolation",
    "line-break",
    "list-style-image",
    "mask-position",
    "mask-repeat",
    "mask-size",
    "mix-blend-mode",
    "outline",
    "outline-color",
    "outline-offset",
    "outline-style",
    "outline-width",
    "overflow-anchor",
    "overscroll-behavior",
    "overscroll-behavior-x",
    "overscroll-behavior-y",
    "page-break-after",
    "page-break-before",
    "page-break-inside",
    "perspective",
    "perspective-origin",
    "quotes",
    "resize",
    "scroll-behavior",
    "scroll-margin",
    "scroll-padding",
    "scroll-snap-align",
    "scroll-snap-type",
    "shape-outside",
    "src",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-opacity",
    "tab-size",
    "text-align-last",
    "text-anchor",
    "text-rendering",
    "text-shadow",
    "text-size-adjust",
    "text-underline-offset",
    "touch-action",
    "transform-box",
    "transform-origin",
    "transform-style",
    "transition",
    "transition-behavior",
    "transition-delay",
    "transition-duration",
    "transition-property",
    "transition-timing-function",
    "unicode-bidi",
    "will-change",
    "word-spacing",
    "writing-mode",
    "zoom",
];

/// These can be numbers without a unit.
const PLAIN: &[&str] = &[
    "opacity",
    "z-index",
    "order",
    "line-height",
    "font-weight",
    "zoom",
    "column-count",
    "columns",
    "scale",
    "aspect-ratio",
    "tab-size",
    "animation-iteration-count",
    "animation",
    "stroke-width",
    "stroke-dasharray",
    "stroke-dashoffset",
    "line-clamp",
    "-webkit-line-clamp",
    "orphans",
    "widows",
    "font",
];

/// One line of a style: its name, its value, and whether it is important.
struct Line {
    name: String,
    value: String,
    is_important: bool,
}

fn read(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = crate::css::sheet::end_of_value(rest);
        let line = &rest[..end];
        rest = rest.get(end + 1..).unwrap_or("");
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let name = if name.starts_with("--") {
            name.into()
        } else {
            name.to_ascii_lowercase()
        };
        let mut value = value.trim();
        let mut is_important = false;
        if let Some((before, last)) = value.rsplit_once('!')
            && last.trim().eq_ignore_ascii_case("important")
        {
            (value, is_important) = (before.trim(), true);
        }
        lines.retain(|line| line.name != name);
        lines.push(Line {
            name,
            value: value.into(),
            is_important,
        });
    }
    lines
}

fn write(lines: &[Line]) -> String {
    let mut text = String::new();
    for line in lines {
        if !text.is_empty() {
            text.push(' ');
        }
        let important = if line.is_important { " !important" } else { "" };
        text.push_str(&format!("{}: {}{important};", line.name, line.value));
    }
    text
}

/// "background-color" for "backgroundColor", if it is a property at all.
pub fn line_name(name: &str) -> Option<String> {
    if name == "cssFloat" {
        return Some("float".into());
    }
    let mut result = String::with_capacity(name.len() + 4);
    if name.starts_with("webkit") || name.starts_with("moz") || name.starts_with("ms") {
        result.push('-');
    }
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            result.push('-');
        }
        result.push(c.to_ascii_lowercase());
    }
    let plain = result.strip_prefix("-webkit-").unwrap_or(&result);
    let plain = plain.strip_prefix("-moz-").unwrap_or(plain);
    let is_known = Property::find(&result).is_some()
        || Property::find(plain).is_some()
        || OTHERS.contains(&plain);
    (is_known && !result.starts_with("--")).then_some(result)
}

/// Would a browser take this value? Only finds the most usual mistake.
fn is_fine(name: &str, value: &str) -> bool {
    if name.starts_with("--") || value.starts_with('0') && value.parse::<f32>() == Ok(0.0) {
        return true;
    }
    let is_number = value.parse::<f32>().is_ok();
    let is_plain = PLAIN.contains(&name)
        || ["flex", "grid", "stroke", "fill"]
            .iter()
            .any(|start| name.starts_with(start));
    !value.contains(';') && (!is_number || is_plain) && value != "NaNpx" && value != "undefined"
}

/// Properties that stand for several others, with the ends of their names.
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// Finds a side in something like "margin: 1px 2px".
fn from_whole(lines: &[Line], name: &str) -> Option<String> {
    let (whole, side) = name.rsplit_once('-')?;
    let side = SIDES.iter().position(|known| *known == side)?;
    if whole != "margin" && whole != "padding" {
        return None;
    }
    let line = lines.iter().find(|line| line.name == whole)?;
    let parts: Vec<&str> = line.value.split_ascii_whitespace().collect();
    let part = match (parts.len(), side) {
        (1, _) => 0,
        (2, side) => side % 2,
        (3, 3) => 1,
        (_, side) => side,
    };
    parts.get(part).map(|part| String::from(*part))
}

impl Engine {
    fn style_lines(&self, id: Id) -> Vec<Line> {
        let element = self.page.tree().element(id);
        read(element.and_then(|e| e.get("style")).unwrap_or(""))
    }

    pub fn style_count(&self, id: Id) -> usize {
        self.style_lines(id).len()
    }

    /// The value for a key of a style object, if it means something there.
    pub fn style_own(&mut self, id: Id, key: Key) -> Option<Value> {
        let lines = match key {
            Key::Index(at) => {
                let line = self.style_lines(id).into_iter().nth(at as usize)?;
                return Some(self.text(&line.name));
            }
            Key::Name(words::LENGTH) => return Some(Value::count(self.style_count(id))),
            Key::Name(_) => self.style_lines(id),
            _ => return None,
        };
        let Key::Name(name) = key else {
            return None;
        };
        let name = line_name(&String::from_utf16_lossy(self.names.text(name)))?;
        let line = lines.iter().find(|line| line.name == name);
        let value = line.map(|line| line.value.clone());
        let value = value.or_else(|| from_whole(&lines, &name));
        Some(self.text(&value.unwrap_or_default()))
    }

    /// Changes a line of a style, or takes it away if the value is empty.
    pub fn change_style(&mut self, id: Id, name: &str, value: &str, is_important: bool) {
        let mut lines = self.style_lines(id);
        let value = value.trim();
        if value.is_empty() {
            let count = lines.len();
            let start = format!("{name}-");
            lines.retain(|line| line.name != name && !line.name.starts_with(&start));
            if lines.len() == count {
                return;
            }
        } else if is_fine(name, value) {
            match lines.iter_mut().find(|line| line.name == name) {
                Some(line) => {
                    if line.value == value && line.is_important == is_important {
                        return;
                    }
                    (line.value, line.is_important) = (value.into(), is_important);
                }
                None => lines.push(Line {
                    name: name.into(),
                    value: value.into(),
                    is_important,
                }),
            }
        } else {
            return;
        }
        let name = self.page.tree_mut().name("style");
        self.change_attribute(id, name, Some(&write(&lines)));
    }

    /// The element of a style object, and which part of it if it only says how that
    /// looks.
    fn style_here(&mut self, value: Value) -> Fallible<(Id, Option<u8>)> {
        if let Kind::Special(special) = self.kind(value) {
            match **special {
                Special::Style(id) => return Ok((id, None)),
                Special::Looks(id, part) => return Ok((id, Some(part))),
                _ => {}
            }
        }
        self.type_error("Illegal invocation: this is not a style")
    }
}

fn get_line(engine: &mut Engine, call: Call) -> Fallible {
    let (id, part) = engine.style_here(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let text = match part {
        Some(part) => engine.look_of(id, part, &name),
        None => {
            let lines = engine.style_lines(id);
            let line = lines.iter().find(|line| line.name == name);
            let value = line.map(|line| line.value.clone());
            value
                .or_else(|| from_whole(&lines, &name))
                .unwrap_or_default()
        }
    };
    Ok(engine.text(&text))
}

fn line_priority(engine: &mut Engine, call: Call) -> Fallible {
    let (id, _) = engine.style_here(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let lines = engine.style_lines(id);
    let is_important = lines
        .iter()
        .any(|line| line.name == name && line.is_important);
    Ok(engine.text(if is_important { "important" } else { "" }))
}

fn set_line(engine: &mut Engine, call: Call) -> Fallible {
    let (id, part) = engine.style_here(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let value = match call.get(engine, 1) {
        Value::Null => String::new(),
        value => engine.to_string(value)?,
    };
    let priority = match call.get(engine, 2) {
        Value::Undefined => String::new(),
        value => engine.to_string(value)?,
    };
    if part.is_none() {
        let is_important = priority.eq_ignore_ascii_case("important");
        engine.change_style(id, &name, &value, is_important);
        engine.react()?;
    }
    Ok(Value::Undefined)
}

fn remove_line(engine: &mut Engine, call: Call) -> Fallible {
    let (id, part) = engine.style_here(call.this)?;
    let name = engine.to_string(call.get(engine, 0))?;
    let lines = engine.style_lines(id);
    let old = lines.into_iter().find(|line| line.name == name);
    if part.is_none() {
        engine.change_style(id, &name, "", false);
    }
    Ok(engine.text(&old.map_or(String::new(), |line| line.value)))
}

fn style_text(engine: &mut Engine, call: Call) -> Fallible {
    let (id, part) = engine.style_here(call.this)?;
    let text = match part {
        Some(_) => String::new(),
        None => write(&engine.style_lines(id)),
    };
    Ok(engine.text(&text))
}

fn set_style_text(engine: &mut Engine, call: Call) -> Fallible {
    let (id, part) = engine.style_here(call.this)?;
    let text = engine.to_string(call.get(engine, 0))?;
    if part.is_none() {
        let name = engine.page.tree_mut().name("style");
        engine.change_attribute(id, name, Some(&write(&read(&text))));
    }
    Ok(Value::Undefined)
}

/// The name of a property in a sheet for the one in a script, or null.
fn name_of_line(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    Ok(match line_name(&name) {
        Some(name) => engine.text(&name),
        None => Value::Null,
    })
}

/// What "CSS.supports" answers.
fn knows_line(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    let condition = match call.get(engine, 1) {
        Value::Undefined => name,
        value => {
            let value = engine.to_string(value)?;
            format!("({name}: {value})")
        }
    };
    let condition = if condition.trim_start().starts_with(['(', 'n', 's']) {
        condition
    } else {
        format!("({condition})")
    };
    let window = crate::css::media::Window {
        width: 0,
        height: 0,
        is_dark: false,
    };

    Ok(crate::css::media::Condition::supports(&condition)
        .fits(&window)
        .into())
}

impl Engine {
    fn texts_of(&mut self, list: Value) -> Fallible<Vec<String>> {
        let list = self.list_of(list)?;
        list.into_iter().map(|text| self.to_string(text)).collect()
    }
}

/// setRules(texts): what is in a style element now, because a script changed that.
fn set_rules(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let rules = engine.texts_of(call.get(engine, 0))?;
    let document = engine.page.document_mut();
    document.changed.insert(id, rules);
    document.tree.version += 1;
    Ok(Value::Undefined)
}

/// adoptSheets(texts): sheets for the page or for a fragment, without any element.
fn adopt_sheets(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    let texts = engine.texts_of(call.get(engine, 0))?;
    let document = engine.page.document_mut();
    let texts = texts.into_iter().map(Into::into).collect();
    document.adopted.insert(id, texts);
    document.tree.version += 1;
    Ok(Value::Undefined)
}
