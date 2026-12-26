//! What pages keep for later: `localStorage`, `sessionStorage` and cookies.

use super::Tool;
use crate::pages::cookies::{self, site::site};
use crate::pages::keep;
use crate::pages::tree::atom;
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::values::{Fallible, Value};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

pub(super) const TOOLS: &[Tool] = &[
    ("stored", 2, stored),
    ("store", 3, store),
    ("storeNames", 1, store_names),
    ("cookies", 0, cookies),
    ("setCookie", 1, set_cookie),
];

/// More than this does not fit into one store, in bytes.
const MOST: usize = 5 << 20;
/// How the names of the files start.
const FILES: &str = "stored-";

/// All pages from the same place have their stores together.
#[derive(Default)]
pub struct Storage {
    /// By where the page is from. These stay when the browser closes.
    lasting: BTreeMap<String, Store>,
    /// These do not.
    passing: BTreeMap<String, Store>,
}

pub type SharedStorage = Rc<RefCell<Storage>>;

#[derive(Default)]
struct Store {
    values: BTreeMap<String, String>,
    /// The names of what changed since the file was written. Another window can change
    /// the file, too.
    changed: BTreeSet<String>,
    /// When the first change was, in milliseconds.
    since: Option<u64>,
}

fn file(from: &str) -> String {
    format!("{FILES}{:016x}", atom(from))
}

/// Reads a file: the place that it is for, and then all names and values. Before each
/// text comes its length.
fn read_file(name: &str) -> Option<(String, BTreeMap<String, String>)> {
    let data = keep::read(name)?;
    let mut rest = &*data;
    let mut next = || {
        let (length, after) = rest.split_first_chunk()?;
        let (text, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        rest = after;
        Some(String::from_utf8_lossy(text).into_owned())
    };
    let from = next()?;
    let mut values = BTreeMap::new();
    while let Some(name) = next() {
        values.insert(name, next()?);
    }
    Some((from, values))
}

fn read_store(from: &str) -> BTreeMap<String, String> {
    let found = read_file(&file(from)).filter(|(known, _)| known == from);
    found.map(|(_, values)| values).unwrap_or_default()
}

impl Storage {
    fn store(&mut self, kind: &str, from: String) -> &mut Store {
        if kind != "local" {
            return self.passing.entry(from).or_default();
        }
        self.lasting.entry(from).or_insert_with_key(|from| Store {
            values: read_store(from),
            ..Store::default()
        })
    }

    /// Writes down what changed, if that was a moment ago or if the browser closes.
    pub fn save(&mut self, is_last: bool) {
        let now = uno::uptime();
        for (from, store) in &mut self.lasting {
            let is_time = |since: u64| is_last || now >= since + keep::DELAY;
            if !store.since.is_some_and(is_time) {
                continue;
            }
            store.since = None;
            let mut all = read_store(from);
            for name in core::mem::take(&mut store.changed) {
                match store.values.get(&name) {
                    Some(value) => drop(all.insert(name, value.clone())),
                    None => drop(all.remove(&name)),
                }
            }
            let mut data = Vec::new();
            let texts = all.iter().flat_map(|(name, value)| [name, value]);
            for text in core::iter::once(from).chain(texts) {
                data.extend((text.len() as u32).to_le_bytes());
                data.extend(text.as_bytes());
            }
            // Nothing but the place is nothing to keep.
            let is_empty = all.is_empty();
            keep::write(&file(from), if is_empty { &[] } else { &data });
        }
    }

    /// Forgets what a site keeps, or all of them.
    pub fn forget(&mut self, host: Option<&str>) {
        let is_it = |from: &str| {
            let name = from.split([':', ' ']).next().unwrap_or("");
            host.is_none_or(|host| site(name) == site(host))
        };
        self.lasting.retain(|from, _| !is_it(from));
        self.passing.retain(|from, _| !is_it(from));
        for name in keep::names(FILES) {
            if host.is_none() || read_file(&name).is_none_or(|(from, _)| is_it(&from)) {
                keep::write(&name, &[]);
            }
        }
    }
}

impl Engine {
    /// Does something with a store of the page. The first thing given is its kind.
    fn with_store<T>(&mut self, call: Call, run: impl FnOnce(&mut Store) -> T) -> Fallible<T> {
        let kind = self.to_string(call.get(self, 0))?;
        let address = &self.page.view.address;
        let from = format!("{} {}", address.host_and_port(), address.is_secure);
        let mut storage = self.page.storage.borrow_mut();
        Ok(run(storage.store(&kind, from)))
    }
}

/// stored(kind, name): a value, or null.
fn stored(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 1))?;
    let value = engine.with_store(call, |store| store.values.get(&name).cloned())?;
    Ok(value.map_or(Value::Null, |value| engine.text(&value)))
}

/// store(kind, name, value): keeps something, or forgets it if the value is null.
/// Returns whether there was room.
fn store(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 1))?;
    let value = match call.get(engine, 2) {
        Value::Null => None,
        value => Some(engine.to_string(value)?),
    };
    let has_room = engine.with_store(call, |store| {
        let is_same = store.values.get(&name) == value.as_ref();
        if is_same {
            return true;
        }
        match value {
            None => drop(store.values.remove(&name)),
            Some(value) => {
                let others = store.values.iter().filter(|(other, _)| **other != name);
                let size: usize = others.map(|(name, value)| name.len() + value.len()).sum();
                if size + name.len() + value.len() > MOST {
                    return false;
                }
                store.values.insert(name.clone(), value);
            }
        }
        store.changed.insert(name);
        store.since.get_or_insert_with(uno::uptime);
        true
    })?;
    Ok(Value::Bool(has_room))
}

fn store_names(engine: &mut Engine, call: Call) -> Fallible {
    let names = engine.with_store(call, |store| {
        store.values.keys().cloned().collect::<Vec<String>>()
    })?;
    let names = names.iter().map(|name| engine.text(name)).collect();
    Ok(engine.list(names))
}

/// cookies(): those that scripts may see, as one text.
fn cookies(engine: &mut Engine, _: Call) -> Fallible {
    let text = cookies::for_script(&engine.page.view.address);
    Ok(engine.text(&text))
}

fn set_cookie(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    cookies::set_by_script(&engine.page.view.address, &text);
    Ok(Value::Undefined)
}
