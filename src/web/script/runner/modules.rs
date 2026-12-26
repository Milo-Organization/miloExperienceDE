//! Gets modules with everything that they need, and runs them in the right order.

use super::loader::{Arrived, ScriptThread, Source, start};
use crate::pages::address::Address;
use crate::pages::load::data_of;
use crate::pages::tree::Id;
use crate::script::run::Engine;
use crate::script::run::objects::Kind;
use crate::script::run::promises::State as Outcome;
use crate::script::run::values::Value;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A module that has to run, with all that it needs.
pub struct Run {
    /// Its name among the modules.
    root: String,
    /// The numbers of all modules in their order, once they are there.
    order: Option<Vec<u32>>,
}

pub enum Step {
    Waits,
    Started,
    Done,
    /// The module itself threw this.
    Threw(Value),
    /// It, or something that it needs, did not load.
    Failed(String),
}

enum State {
    Waiting(Source),
    Loading(ScriptThread),
    /// Its number in the engine, and the addresses of those that it needs.
    Ready(u32, Vec<String>),
    Failed(String),
}

#[derive(Default)]
pub struct Modules {
    /// By their addresses. Those in the page itself have a number for that.
    all: BTreeMap<String, State>,
    /// Names that stand for addresses.
    map: Vec<(String, String)>,
}

impl Modules {
    /// Reads where modules with names are.
    pub fn read_map(&mut self, engine: &mut Engine, text: &str) {
        let units: Vec<u16> = text.encode_utf16().collect();
        let base = engine.page.document().base.clone();
        let read = || {
            let map = engine.read_json(&units.into())?;
            let imports = engine.get_str(map, "imports")?;
            let Value::Object(id) = imports else {
                return Ok(());
            };
            for key in engine.own_names(id)? {
                let name = engine.key_string(key);
                let value = engine.get(imports, key)?;
                let address = engine.to_string(value)?;
                if let Some(address) = base.join(&address) {
                    self.map.push((name, address.to_string()));
                }
            }
            Ok::<(), Value>(())
        };
        if let Err(error) = read() {
            engine.report(error);
        }
        // The longest name that fits is the right one.
        self.map
            .sort_by_key(|(name, _)| core::cmp::Reverse(name.len()));
    }

    /// Adds a module of the page.
    pub fn start(&mut self, source: Source, node: Id) -> Run {
        let root = match &source {
            Source::There(address) => address.to_string(),
            Source::Here(..) => format!("#{node}"),
        };
        self.want(&root, source);
        Run { root, order: None }
    }

    fn want(&mut self, name: &str, source: Source) {
        if !self.all.contains_key(name) {
            self.all.insert(name.to_string(), State::Waiting(source));
        }
    }

    /// The address for a name that a module writes.
    fn find(&self, name: &str, from: &str) -> Result<String, String> {
        for (known, address) in &self.map {
            if known == name {
                return Ok(address.clone());
            }
            if known.ends_with('/')
                && let Some(rest) = name.strip_prefix(known.as_str())
            {
                return Ok(format!("{address}{rest}"));
            }
        }
        let is_address = ["/", "./", "../"]
            .iter()
            .any(|start| name.starts_with(start))
            || name.contains("://");
        if name.starts_with("data:") {
            return Ok(name.to_string());
        }
        let address = Address::parse(from).filter(|_| is_address);
        match address.and_then(|from| from.join(name)) {
            Some(address) => Ok(address.to_string()),
            None => Err(format!("there is no module \"{name}\"")),
        }
    }

    fn want_address(&mut self, address: &str) {
        let source = match data_of(address) {
            Some(data) => Source::Here(String::from_utf8_lossy(&data).into_owned(), address.into()),
            None => match Address::parse(address) {
                Some(address) => Source::There(address),
                None => return,
            },
        };
        self.want(address, source);
    }

    /// Starts to load, and takes what is there.
    pub fn go_on(&mut self, engine: &mut Engine, page: &Address, room: &mut usize) {
        let is_loading = |state: &&State| matches!(state, State::Loading(_));
        *room = room.saturating_sub(self.all.values().filter(is_loading).count());
        loop {
            let mut wanted = Vec::new();
            for state in self.all.values_mut() {
                match state {
                    State::Waiting(source) if *room > 0 => {
                        *room -= 1;
                        *state = match start(source.clone(), page.clone(), true) {
                            Ok(thread) => State::Loading(thread),
                            Err(problem) => State::Failed(problem),
                        };
                    }
                    State::Loading(thread) if thread.is_done() => {
                        let State::Loading(thread) =
                            core::mem::replace(state, State::Failed(String::new()))
                        else {
                            continue;
                        };
                        let fetched = match thread.wait() {
                            Arrived::Script(Ok(fetched)) => fetched,
                            Arrived::Script(Err(problem)) => {
                                *state = State::Failed(problem);
                                continue;
                            }
                            Arrived::Reply(_) => continue,
                        };
                        engine.link(fetched.built, fetched.address, false);
                        let number = engine.modules.len() - 1;
                        *state = State::Ready(number as u32, Vec::new());
                        wanted.push(number);
                    }
                    _ => {}
                }
            }
            if wanted.is_empty() {
                return;
            }
            for number in wanted {
                self.find_others(engine, number);
            }
        }
    }

    /// Finds the addresses of everything that a module needs.
    fn find_others(&mut self, engine: &Engine, number: usize) {
        let module = &engine.modules[number];
        let mut others = Vec::new();
        let mut problem = None;
        for &name in &module.wants {
            let name = String::from_utf16_lossy(engine.names.text(name));
            match self.find(&name, &module.address) {
                Ok(address) => {
                    self.want_address(&address);
                    others.push(address);
                }
                Err(text) => problem = Some(text),
            }
        }
        for state in self.all.values_mut() {
            if let State::Ready(known, needs) = state
                && *known as usize == number
            {
                match problem {
                    Some(problem) => *state = State::Failed(problem),
                    None => *needs = others,
                }
                return;
            }
        }
    }

    /// All modules for one, with those first that others need.
    fn order(&self, root: &str) -> Result<Option<Vec<u32>>, String> {
        let mut order = Vec::new();
        let mut seen = BTreeSet::new();
        let mut todo = Vec::from([(root, 0)]);
        seen.insert(root);
        while let Some((name, next)) = todo.pop() {
            match self.all.get(name) {
                Some(State::Ready(number, needs)) => match needs.get(next) {
                    Some(need) => {
                        todo.push((name, next + 1));
                        if seen.insert(need) {
                            todo.push((need, 0));
                        }
                    }
                    None => order.push(*number),
                },
                Some(State::Failed(problem)) => return Err(format!("{problem} ({name})")),
                Some(_) => return Ok(None),
                None => return Err(format!("there is no module at {name}")),
            }
        }
        Ok(Some(order))
    }

    /// Goes on with a module. Only while no other script runs.
    pub fn step(&mut self, engine: &mut Engine, run: &mut Run) -> Step {
        if run.order.is_none() {
            let order = match self.order(&run.root) {
                Ok(Some(order)) => order,
                Ok(None) => return Step::Waits,
                Err(problem) => return Step::Failed(problem),
            };
            for state in self.all.values() {
                let State::Ready(number, needs) = state else {
                    continue;
                };
                if order.contains(number) {
                    let numbers = needs.iter().filter_map(|need| self.number(need));
                    engine.modules[*number as usize].others = numbers.collect();
                }
            }
            run.order = Some(order);
        }
        for &number in run.order.iter().flatten() {
            let Some(result) = engine.modules[number as usize].result else {
                engine.start_module(number);
                return Step::Started;
            };
            let Kind::Promise(promise) = engine.kind(result) else {
                continue;
            };
            match promise.state {
                Outcome::Waiting => return Step::Waits,
                Outcome::Failed => return Step::Threw(promise.value),
                Outcome::Done => {}
            }
        }
        Step::Done
    }

    fn number(&self, name: &str) -> Option<u32> {
        match self.all.get(name) {
            Some(State::Ready(number, _)) => Some(*number),
            _ => None,
        }
    }

    /// Starts to load modules that running scripts ask for.
    pub fn take_imports(&mut self, engine: &mut Engine) {
        for place in 0..engine.page.imports.len() {
            let import = &engine.page.imports[place];
            if import.run.is_some() || import.problem.is_some() {
                continue;
            }
            match self.find(&import.name, &import.from) {
                Ok(root) => {
                    self.want_address(&root);
                    engine.page.imports[place].run = Some(Run { root, order: None });
                }
                Err(problem) => engine.page.imports[place].problem = Some(problem),
            }
        }
    }

    /// Goes on with those. Returns whether something started.
    pub fn step_imports(&mut self, engine: &mut Engine) -> bool {
        let mut place = 0;
        while place < engine.page.imports.len() {
            let import = &mut engine.page.imports[place];
            let step = match (import.problem.take(), import.run.take()) {
                (Some(problem), _) => Step::Failed(problem),
                (None, Some(mut run)) => {
                    let step = self.step(engine, &mut run);
                    engine.page.imports[place].run = Some(run);
                    step
                }
                (None, None) => Step::Waits,
            };
            let promise = engine.page.imports[place].promise;
            match step {
                Step::Waits => {
                    place += 1;
                    continue;
                }
                Step::Started => return true,
                Step::Done => {
                    let root = engine.page.imports[place].run.as_ref().map(|run| &run.root);
                    let number = root.and_then(|root| self.number(root));
                    let object = number.map_or(Value::Undefined, |n| engine.module_object(n));
                    engine.resolve(promise, object);
                }
                Step::Threw(error) => engine.reject(promise, error),
                Step::Failed(problem) => {
                    let text = format!("Failed to fetch dynamically imported module: {problem}");
                    let error = engine.type_error::<Value>(&text);
                    engine.reject(promise, error.err().unwrap_or(Value::Undefined));
                }
            }
            engine.page.imports.remove(place);
            return true;
        }
        false
    }

    pub fn is_loading(&self) -> bool {
        let is_open = |state: &State| matches!(state, State::Loading(_) | State::Waiting(_));
        self.all.values().any(is_open)
    }

    pub fn end(self) -> Vec<ScriptThread> {
        let states = self.all.into_values();
        let threads = states.filter_map(|state| match state {
            State::Loading(thread) => Some(thread),
            _ => None,
        });
        threads.collect()
    }
}
