//! Takes addresses apart, for "URL" in scripts. Unlike the ones that the browser can
//! open, these can be of any kind.

use super::Tool;
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[("takeApart", 2, take_apart)];

/// Everything in an address. The marks between the parts are not in them.
#[derive(Clone, Default)]
struct Parts {
    /// Like "https".
    kind: String,
    user: String,
    password: String,
    /// Only some kinds have one.
    host: Option<String>,
    port: String,
    path: String,
    question: Option<String>,
    part: Option<String>,
}

/// The kinds with hosts and folders, and their usual ports.
const USUAL: &[(&str, &str)] = &[
    ("http", "80"),
    ("https", "443"),
    ("ws", "80"),
    ("wss", "443"),
    ("ftp", "21"),
    ("file", ""),
];

fn is_usual(kind: &str) -> bool {
    USUAL.iter().any(|(known, _)| *known == kind)
}

/// Writes characters that have no place somewhere as "%" and their number.
fn encode(text: &str, bad: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_graphic() && !bad.contains(c) || c == ' ' && !bad.contains(' ') {
            result.push(c);
            continue;
        }
        for byte in c.encode_utf8(&mut [0; 4]).bytes() {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

const IN_PART: &str = " \"<>`";
const IN_QUESTION: &str = " \"#<>'";
const IN_PATH: &str = " \"#<>?`{}^";
const IN_USER: &str = " \"#<>?`{}/:;=@[\\]^|";

fn read(text: &str, base: Option<&Parts>) -> Option<Parts> {
    let text = text.trim_matches(|c: char| c <= ' ');
    let text = text.replace(['\t', '\n', '\r'], "");
    let (rest, part) = match text.split_once('#') {
        Some((rest, part)) => (rest, Some(encode(part, IN_PART))),
        None => (text.as_str(), None),
    };
    let is_letter = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    let kind = rest.split_once(':').filter(|(kind, _)| {
        kind.starts_with(|c: char| c.is_ascii_alphabetic()) && kind.chars().all(is_letter)
    });
    let mut parts = Parts {
        part,
        ..Parts::default()
    };
    let rest = match kind {
        Some((kind, rest)) => {
            parts.kind = kind.to_ascii_lowercase();
            let is_same = base.is_some_and(|base| base.kind == parts.kind);
            let has_host = rest.starts_with("//") || rest.starts_with("\\\\");
            if !is_usual(&parts.kind) && !has_host {
                let (path, question) = split_question(rest);
                parts.question = question.map(|question| encode(question, " \"#<>"));
                parts.path = if path.starts_with('/') {
                    without_dots(&encode(path, IN_PATH))
                } else {
                    encode(path, "")
                };
                return Some(parts);
            }
            if has_host || !is_same || parts.kind == "file" {
                let start = |c| c == '/' || c == '\\' && is_usual(&parts.kind);
                let start = if is_usual(&parts.kind) {
                    rest.trim_start_matches(start)
                } else {
                    &rest[2..]
                };
                return with_host(parts, start);
            }
            rest
        }
        None => {
            parts.kind = base?.kind.clone();
            rest
        }
    };
    // From here on it is relative to the base.
    let base = base?;
    let changed;
    let rest = if is_usual(&parts.kind) {
        let (path, question) = split_question(rest);
        let question = question.map_or(String::new(), |question| format!("?{question}"));
        changed = path.replace('\\', "/") + &question;
        &changed
    } else {
        rest
    };
    if let Some(rest) = rest.strip_prefix("//") {
        return with_host(parts, rest);
    }
    (parts.user, parts.password) = (base.user.clone(), base.password.clone());
    (parts.host, parts.port) = (base.host.clone(), base.port.clone());
    if base.host.is_none() && !base.path.starts_with('/') && !rest.is_empty() {
        return None;
    }
    let (path, question) = split_question(rest);
    parts.question = question.map(|question| encode(question, IN_QUESTION));
    parts.path = if path.is_empty() {
        if question.is_none() {
            parts.question = base.question.clone();
        }
        base.path.clone()
    } else if path.starts_with('/') {
        without_dots(&encode(path, IN_PATH))
    } else {
        let folder = base.path.rfind('/').map_or("/", |at| &base.path[..=at]);
        without_dots(&format!("{folder}{}", encode(path, IN_PATH)))
    };
    Some(parts)
}

fn split_question(text: &str) -> (&str, Option<&str>) {
    match text.split_once('?') {
        Some((path, question)) => (path, Some(question)),
        None => (text, None),
    }
}

/// Reads everything from the host on.
fn with_host(mut parts: Parts, text: &str) -> Option<Parts> {
    let usual = USUAL.iter().find(|(kind, _)| *kind == parts.kind);
    let is_end = |c: char| c == '/' || c == '?' || c == '\\' && usual.is_some();
    let (host, rest) = text.split_at(text.find(is_end).unwrap_or(text.len()));
    let host = match host.rsplit_once('@') {
        Some((user, host)) => {
            let (user, password) = user.split_once(':').unwrap_or((user, ""));
            parts.user = encode(user, IN_USER);
            parts.password = encode(password, IN_USER);
            host
        }
        None => host,
    };
    let end = host.rfind(']').map_or(0, |at| at + 1);
    let (host, port) = match host[end..].find(':') {
        Some(at) => (&host[..end + at], &host[end + at + 1..]),
        None => (host, ""),
    };
    if !port.is_empty() {
        let port: u16 = port.parse().ok()?;
        if usual.is_none_or(|(_, usual)| *usual != port.to_string()) {
            parts.port = port.to_string();
        }
    }
    let host = crate::pages::load::decoded(host).to_lowercase();
    let is_bad = |c: char| c <= ' ' || "#%/:<>?@\\^|\"`{}".contains(c);
    if !host.starts_with('[') && host.contains(is_bad)
        || host.is_empty() && usual.is_some() && parts.kind != "file"
    {
        return None;
    }
    parts.host = Some(host);
    let (path, question) = split_question(rest);
    let bad = if usual.is_some() {
        IN_QUESTION
    } else {
        " \"#<>"
    };
    parts.question = question.map(|question| encode(question, bad));
    parts.path = if usual.is_some() {
        without_dots(&encode(&path.replace('\\', "/"), IN_PATH))
    } else {
        encode(path, IN_PATH)
    };
    Some(parts)
}

/// Takes "." and ".." out of a path. There is always a slash at the start.
fn without_dots(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let path = path.strip_prefix('/').unwrap_or(path);
    let count = path.split('/').count();
    for (at, part) in path.split('/').enumerate() {
        let is_last = at + 1 == count;
        match part.to_ascii_lowercase().as_str() {
            "." | "%2e" => {
                if is_last {
                    parts.push("");
                }
            }
            ".." | "%2e%2e" | ".%2e" | "%2e." => {
                parts.pop();
                if is_last {
                    parts.push("");
                }
            }
            _ => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// takeApart(text, base): a list with the parts, or null if it makes no sense.
fn take_apart(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let base = match call.get(engine, 1) {
        Value::Undefined => None,
        base => {
            let base = engine.to_string(base)?;
            match read(&base, None) {
                Some(base) => Some(base),
                None => return Ok(Value::Null),
            }
        }
    };
    let Some(parts) = read(&text, base.as_ref()) else {
        return Ok(Value::Null);
    };
    let has_host = parts.host.is_some();
    let list = [
        parts.kind + ":",
        parts.user,
        parts.password,
        parts.host.unwrap_or_default(),
        parts.port,
        parts.path,
    ];
    let mut list: Vec<Value> = list.iter().map(|part| engine.text(part)).collect();
    for part in [parts.question, parts.part] {
        list.push(part.map_or(Value::Null, |part| engine.text(&part)));
    }
    list.push(has_host.into());
    Ok(engine.list(list))
}
