//! Turns the tree of a script into steps.

mod assign;
mod classes;
mod exits;
mod expressions;
mod functions;
mod loops;
mod statements;
mod variables;

use super::code::{Built, Code, Export, Op};
use super::names::{Name, Names};
use super::read::parse;
use super::read::scopes::Scopes;
use super::read::tokens::Problem;
use super::read::tree::{Expression, Statement};
use alloc::string::String;
use alloc::vec::Vec;
use exits::Exit;
use variables::{Open, Place};

/// The function that gets built.
#[derive(Default)]
struct Work {
    code: Code,
    /// The next free variable.
    next: u32,
    /// What "break", "return" and so on have to leave.
    exits: Vec<Exit>,
    /// Labels right in front of the next loop.
    labels: Vec<Name>,
    /// Jumps out of the "?." that is being built.
    chains: Vec<Vec<usize>>,
}

struct Builder {
    scopes: Scopes,
    names: Names,
    codes: Vec<Code>,
    work: Work,
    /// All scopes around this place, also those of functions around this one.
    open: Vec<Open>,
    /// Private names of the classes around this place.
    privates: Vec<Vec<(Name, Name)>>,
    /// To tell the private names of classes apart.
    script: u32,
    classes: u32,
    is_module: bool,
    /// Variables from other modules: the name here, the variable with all of that
    /// module, and the name there.
    imports: Vec<(Name, Name, Option<Name>)>,
}

/// Reads and builds a script. The number has to be another one for every script.
pub fn build(text: String, is_module: bool, number: u32) -> Result<Built, Problem> {
    let script = parse::read(&text, is_module)?;
    let mut builder = Builder {
        scopes: script.scopes,
        names: script.names,
        codes: Vec::new(),
        work: Work::default(),
        open: Vec::new(),
        privates: Vec::new(),
        script: number,
        classes: 0,
        is_module,
        imports: Vec::new(),
    };
    for import in &script.imports {
        let names = import.names.iter();
        let names = names.map(|&(there, here)| (here, import.all, there));
        builder.imports.extend(names);
    }
    builder.codes.push(Code::default());
    builder.work.code.is_strict = script.is_strict;
    // Modules can wait for others in the middle of everything.
    builder.work.code.is_async = is_module;
    builder.open_script(script.scope);
    let mut body = script.body;
    let last = match body.last() {
        Some(Statement::Expression(_)) if !is_module => body.pop(),
        _ => None,
    };
    builder.hoist(&body);
    builder.statements(&body);
    if let Some(Statement::Expression(last)) = &last {
        builder.value(last);
    } else {
        builder.add(Op::Undefined);
    }
    builder.add(Op::Return);
    let place = |builder: &Builder, name| match builder.find(name) {
        Some((_, Place::Far(place), _)) => Some(place),
        _ => None,
    };
    let mut exports = Vec::new();
    for &(own, name) in &script.exports {
        let import = script.imports.iter().enumerate().find_map(|(at, import)| {
            let found = import.names.iter().find(|&&(_, here)| here == own)?;
            Some(Export::Import(at as u32, found.0))
        });
        let export = import.or_else(|| place(&builder, own).map(Export::Variable));
        exports.extend(export.map(|export| (name, export)));
    }
    let alls = script.imports.iter();
    let alls = alls.map(|import| place(&builder, import.all).unwrap_or(0));
    let alls = alls.collect();
    builder.close_scope();
    builder.codes[0] = builder.work.code;
    Ok(Built {
        codes: builder.codes,
        names: builder.names,
        text: text.into(),
        is_module,
        imports: script.imports,
        passed_on: script.passed_on,
        exports,
        alls,
    })
}

impl Builder {
    fn add(&mut self, op: Op) -> usize {
        self.work.code.ops.push(op);
        self.work.code.ops.len() - 1
    }

    /// The same, if nobody needs its place.
    fn put(&mut self, op: Op) {
        self.work.code.ops.push(op);
    }

    /// The place of the next step, for jumps back to it.
    fn here(&self) -> u32 {
        self.work.code.ops.len() as u32
    }

    /// Makes a jump go to the next step.
    fn land(&mut self, jump: usize) {
        let here = self.work.code.ops.len();
        self.work.code.ops[jump].set_target(here);
    }

    fn land_all(&mut self, jumps: Vec<usize>) {
        jumps.into_iter().for_each(|jump| self.land(jump));
    }

    /// Remembers where in the text the next step comes from.
    fn note(&mut self, place: u32) {
        let here = self.here();
        self.work.code.places.push((here, place));
    }

    /// A variable without a name.
    fn hidden(&mut self) -> u32 {
        let slot = self.work.next;
        self.work.next += 1;
        let code = &mut self.work.code;
        code.variables = code.variables.max(self.work.next);
        slot
    }

    fn statements(&mut self, body: &[Statement]) {
        body.iter().for_each(|statement| self.statement(statement));
    }

    fn values(&mut self, list: &[Expression]) {
        list.iter().for_each(|value| self.value(value));
    }
}
