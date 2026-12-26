//! Puts scripts that got built into the engine.

use super::modules::{Module, Where};
use super::values::{ScopeId, Value};
use super::{Engine, Source, Unit};
use crate::script::code::{Built, Export, Op};
use crate::script::names::{Name, words};
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

impl Engine {
    /// Adds a script. Returns its first unit.
    pub fn link(&mut self, built: Built, address: String, is_hidden: bool) -> u32 {
        let names: Vec<Name> = (0..built.names.len() as Name)
            .map(|name| {
                if name < words::COUNT {
                    name
                } else {
                    self.names.add(built.names.text(name))
                }
            })
            .collect();
        let new = |name: Name| names[name as usize];
        let first = self.units.len() as u32;
        let module = built.is_module.then_some(self.modules.len() as u32);
        let mut lines = Vec::from([0]);
        let bytes = built.text.bytes().enumerate();
        lines.extend(
            bytes
                .filter(|&(_, b)| b == b'\n')
                .map(|(at, _)| at as u32 + 1),
        );
        let source = Rc::new(Source {
            address: address.clone(),
            text: built.text,
            lines,
            is_hidden,
            module,
        });
        for mut code in built.codes {
            code.name = new(code.name);
            code.ops.iter_mut().for_each(|op| op.rename(new));
            code.ops.shrink_to_fit();
            code.places.shrink_to_fit();
            for (pattern, flags) in &mut code.patterns {
                (*pattern, *flags) = (new(*pattern), new(*flags));
            }
            for (texts, raw) in &mut code.texts {
                texts
                    .iter_mut()
                    .flatten()
                    .for_each(|name| *name = new(*name));
                raw.iter_mut().for_each(|name| *name = new(*name));
            }
            self.units.push(Rc::new(Unit {
                code,
                first,
                is_main: self.units.len() == first as usize,
                source: source.clone(),
            }));
        }
        if built.is_module {
            let mut wants: Vec<Name> = Vec::new();
            let mut want = |from: Name| {
                let from = new(from);
                let known = wants.iter().position(|&want| want == from);
                known.unwrap_or_else(|| {
                    wants.push(from);
                    wants.len() - 1
                })
            };
            let imports: Vec<usize> = built.imports.iter().map(|i| want(i.from)).collect();
            let mut exports = BTreeMap::new();
            let mut stars = Vec::new();
            for passed in &built.passed_on {
                let from = want(passed.from);
                for &(there, name) in &passed.names {
                    match name {
                        Some(name) => {
                            let there = there.map(new);
                            exports.insert(new(name), Where::Other(from, there));
                        }
                        None => stars.push(from),
                    }
                }
            }
            for (name, export) in built.exports {
                let place = match export {
                    Export::Variable(place) => Where::Here(place),
                    Export::Import(import, there) => {
                        Where::Other(imports[import as usize], there.map(new))
                    }
                };
                exports.insert(new(name), place);
            }
            let unit = &self.units[first as usize];
            // The first step opens the scope with all variables, but others need to
            // know that before this runs.
            let mut values = Vec::new();
            if let Some(Op::OpenScope(0)) = unit.code.ops.first() {
                let shape = &unit.code.shapes[0];
                values.resize(shape.size as usize, Value::Undefined);
                for &hole in &shape.holes {
                    values[hole as usize] = Value::Hole;
                }
            }
            let scope: ScopeId = self.heap.add_scope(None, values);
            self.modules.push(Module {
                address,
                unit: first,
                scope,
                wants,
                others: Vec::new(),
                imports: built.alls.into_iter().zip(imports).collect(),
                exports,
                stars,
                object: None,
                result: None,
            });
        }
        first
    }
}
