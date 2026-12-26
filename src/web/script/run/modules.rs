//! Modules: scripts that get things from each other.

use super::Engine;
use super::objects::{Kind, Object};
use super::promises::After;
use super::values::{Fallible, Id, ScopeId, Value};
use crate::script::names::{Name, words};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

pub struct Module {
    pub address: String,
    pub unit: u32,
    pub scope: ScopeId,
    /// The addresses of modules that this one needs, as it writes them.
    pub wants: Vec<Name>,
    /// The modules for those, once they are there.
    pub others: Vec<u32>,
    /// Variables that get everything of another module, and which of `wants`.
    pub imports: Vec<(u32, usize)>,
    pub exports: BTreeMap<Name, Where>,
    /// Modules that this one passes on completely.
    pub stars: Vec<usize>,
    /// The object with everything that it gives.
    pub object: Option<Id>,
    /// The promise for its end, once it started.
    pub result: Option<Value>,
}

/// Where something that a module gives comes from.
#[derive(Clone, Copy)]
pub enum Where {
    Here(u32),
    /// Another module, and the name there. Nothing means all of it.
    Other(usize, Option<Name>),
}

impl Module {
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        self.object.iter().for_each(|&id| add(Value::Object(id)));
        self.result.iter().for_each(|&value| add(value));
    }
}

impl Engine {
    pub fn module_get(&mut self, module: u32, name: Name) -> Option<Value> {
        self.module_find(module, name, 0)
    }

    fn module_find(&mut self, at: u32, name: Name, depth: usize) -> Option<Value> {
        if depth > 50 {
            return None;
        }
        let module = &self.modules[at as usize];
        match module.exports.get(&name).copied() {
            Some(Where::Here(place)) => {
                let scope = self.heap.scopes.get(module.scope.0);
                Some(scope.values[place as usize])
            }
            Some(Where::Other(from, there)) => {
                let other = *module.others.get(from)?;
                match there {
                    Some(there) => self.module_find(other, there, depth + 1),
                    None => Some(self.module_object(other)),
                }
            }
            None if name == words::DEFAULT => None,
            None => {
                let stars = module.stars.iter();
                let others: Vec<u32> = stars
                    .filter_map(|&s| module.others.get(s).copied())
                    .collect();
                let mut others = others.into_iter();
                others.find_map(|other| self.module_find(other, name, depth + 1))
            }
        }
    }

    pub fn module_names(&self, module: u32) -> Vec<Name> {
        let mut names = BTreeSet::new();
        let mut rest = Vec::from([module]);
        let mut seen = BTreeSet::new();
        while let Some(at) = rest.pop() {
            if !seen.insert(at) {
                continue;
            }
            let module = &self.modules[at as usize];
            names.extend(module.exports.keys().copied());
            let stars = module.stars.iter();
            rest.extend(stars.filter_map(|&star| module.others.get(star).copied()));
        }
        names.into_iter().collect()
    }

    /// The object with everything that a module gives.
    pub fn module_object(&mut self, module: u32) -> Value {
        if let Some(object) = self.modules[module as usize].object {
            return Value::Object(object);
        }
        let mut object = Object::new(Kind::Module(module), None);
        object.is_closed = true;
        let object = self.heap.add_object(object);
        self.modules[module as usize].object = Some(object);
        Value::Object(object)
    }

    /// Runs a module that has everything it needs, while nothing else runs.
    pub fn start_module(&mut self, at: u32) {
        let module = &self.modules[at as usize];
        let (unit, scope) = (module.unit, module.scope);
        for (variable, want) in module.imports.clone() {
            if let Some(&other) = self.modules[at as usize].others.get(want) {
                let object = self.module_object(other);
                self.heap.scopes.get_mut(scope.0).values[variable as usize] = object;
            }
        }
        let main = self.closure(unit, Some(scope), None);
        self.start_task_for(After::Module(at), main, Value::Undefined, &[]);
    }

    /// Keeps the promise for the end of a module.
    pub fn end_module(&mut self, at: u32, result: Fallible) {
        let promise = match result {
            Ok(value) => self.promise_for(value),
            Err(error) => {
                let promise = self.new_promise();
                self.reject(promise, error);
                promise
            }
        };
        // Whoever wanted the module looks at it.
        if let Some(promise) = self.promise(promise) {
            promise.is_handled = true;
        }
        self.modules[at as usize].result = Some(Value::Object(promise));
    }
}
