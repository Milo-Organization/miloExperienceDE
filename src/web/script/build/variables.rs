//! Finds places for variables: on the stack, or in a scope of their own if
//! functions inside use them too.

use super::Builder;
use crate::script::code::{Op, Shape};
use crate::script::names::{Name, words};
use crate::script::read::scopes::{Kind, Owner, ScopeId};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// On the stack.
    Near(u32),
    /// In a scope that lives on its own.
    Far(u32),
    /// All scripts of the page share it.
    Global,
}

/// A scope that the builder is in.
pub struct Open {
    pub id: ScopeId,
    places: Vec<Place>,
    /// Has the line run that gives it its value?
    ready: Vec<bool>,
    /// Something checks whether it has one.
    has_check: Vec<bool>,
    /// The shape of its own scope, if it has one.
    shape: Option<u32>,
    /// Where free variables started.
    next: u32,
    /// Are all steps after the start of a variable sure to come later?
    pub is_in_order: bool,
}

impl Builder {
    /// Opens the scope of the script itself.
    pub(super) fn open_script(&mut self, id: ScopeId) {
        if self.scopes.list[id as usize].owner == Owner::Module {
            self.open_scope(id, 0);
            return;
        }
        let scope = &self.scopes.list[id as usize];
        let list: Vec<_> = scope.variables.iter().map(|v| (v.name, v.kind)).collect();
        self.open.push(Open {
            id,
            places: alloc::vec![Place::Global; list.len()],
            ready: alloc::vec![true; list.len()],
            has_check: alloc::vec![false; list.len()],
            shape: None,
            next: self.work.next,
            is_in_order: true,
        });
        for (name, kind) in list {
            self.add(match kind {
                Kind::Let | Kind::Const => Op::NewLet(kind == Kind::Const, name),
                _ => Op::NewVar(name),
            });
        }
    }

    /// Opens a scope. The first variables can already have places on the stack.
    pub(super) fn open_scope(&mut self, id: ScopeId, given: u32) {
        let next = self.work.next;
        let scope = &self.scopes.list[id as usize];
        let count = scope.variables.len();
        let mut places = Vec::with_capacity(count);
        let mut far = 0;
        for (at, variable) in scope.variables.iter().enumerate() {
            places.push(if variable.is_shared {
                far += 1;
                Place::Far(far - 1)
            } else if (at as u32) < given {
                Place::Near(at as u32)
            } else {
                self.work.next += 1;
                Place::Near(self.work.next - 1)
            });
        }
        let ready = scope.variables.iter();
        let ready = ready.map(|v| !matches!(v.kind, Kind::Let | Kind::Const));
        let ready = ready.collect();
        let code = &mut self.work.code;
        code.variables = code.variables.max(self.work.next);
        let shape = (far > 0).then(|| {
            code.shapes.push(Shape {
                size: far,
                holes: Vec::new(),
            });
            code.shapes.len() as u32 - 1
        });
        self.open.push(Open {
            id,
            places,
            ready,
            has_check: alloc::vec![false; count],
            shape,
            next,
            is_in_order: true,
        });
        if let Some(shape) = shape {
            self.add(Op::OpenScope(shape));
        }
    }

    /// Does the innermost scope live on its own?
    pub(super) fn is_far(&self) -> bool {
        self.open.last().is_some_and(|open| open.shape.is_some())
    }

    /// Ends the innermost scope. The step that closes it is up to the caller,
    /// because most ways out are jumps.
    pub(super) fn close_scope(&mut self) {
        let Some(open) = self.open.pop() else {
            return;
        };
        for (place, has_check) in open.places.iter().zip(&open.has_check) {
            match (place, has_check, open.shape) {
                (Place::Near(slot), true, _) => self.work.code.holes.push(*slot),
                (Place::Far(slot), true, Some(shape)) => {
                    self.work.code.shapes[shape as usize].holes.push(*slot);
                }
                _ => {}
            }
        }
        self.work.next = open.next;
    }

    /// Runs something in a scope of its own.
    pub(super) fn in_scope(&mut self, id: ScopeId, action: impl FnOnce(&mut Self)) {
        self.open_scope(id, 0);
        let is_far = self.is_far();
        action(self);
        if is_far {
            self.add(Op::CloseScopes(1));
        }
        self.close_scope();
    }

    /// How many scopes with their own life are open in this function.
    pub(super) fn depth(&self) -> u32 {
        let own = self.open.iter().rev().take_while_inclusive(|open| {
            let owner = self.scopes.list[open.id as usize].owner;
            owner == Owner::Block
        });
        own.filter(|open| open.shape.is_some()).count() as u32
    }

    /// Finds a variable: the scope it is in, its place, and how many scopes that is
    /// away.
    pub(super) fn find(&self, name: Name) -> Option<((usize, u32), Place, u16)> {
        self.find_from(name, self.open.len())
    }

    fn find_from(&self, name: Name, from: usize) -> Option<((usize, u32), Place, u16)> {
        let mut away = 0;
        for (at, open) in self.open[..from].iter().enumerate().rev() {
            if let Some(variable) = self.scopes.list[open.id as usize].find(name) {
                return Some(((at, variable), open.places[variable as usize], away));
            }
            away += u16::from(open.shape.is_some());
        }
        None
    }

    fn kind(&self, (at, variable): (usize, u32)) -> Kind {
        let scope = &self.scopes.list[self.open[at].id as usize];
        scope.variables[variable as usize].kind
    }

    /// From now on, the variable has a value.
    pub(super) fn set_ready(&mut self, name: Name) {
        if let Some(((at, variable), ..)) = self.find(name)
            && self.open[at].is_in_order
        {
            self.open[at].ready[variable as usize] = true;
        }
    }

    /// "this" of a class that extends another one is only there after "super()".
    pub(super) fn set_late(&mut self, name: Name) {
        if let Some(((at, variable), ..)) = self.find(name) {
            self.open[at].ready[variable as usize] = false;
        }
    }

    /// Makes a step check that the variable has a value, if it may have none.
    fn check(&mut self, name: Name, (at, variable): (usize, u32)) {
        let open = &mut self.open[at];
        if !open.ready[variable as usize] {
            open.has_check[variable as usize] = true;
            self.add(Op::Check(name));
        }
    }

    /// The objects of "with" around here that may have something with this name.
    fn objects(&self, name: Name) -> Vec<Op> {
        let mut found = Vec::new();
        if name <= words::WITH || name == words::NEW_TARGET || name == words::SELF {
            return found;
        }
        let mut away = 0;
        for open in self.open.iter().rev() {
            let scope = &self.scopes.list[open.id as usize];
            if scope.find(name).is_some() {
                break;
            }
            if scope.find(words::WITH).is_some() {
                found.push(Op::GetFar(away, 0));
            }
            away += u16::from(open.shape.is_some());
        }
        found
    }

    /// Asks an object of "with" for a name. The jump is for when it has none.
    fn ask_object(&mut self, name: Name, object: Op) -> usize {
        self.add(Op::Text(name));
        self.add(object);
        self.add(Op::In);
        let other = self.add(Op::JumpIfNot(0));
        self.add(object);
        other
    }

    /// Looks for a name in the objects of "with". Returns the jumps for when one has it.
    pub(super) fn get_with(&mut self, name: Name) -> Vec<usize> {
        let mut done = Vec::new();
        for object in self.objects(name) {
            let other = self.ask_object(name, object);
            self.add(Op::Member(name));
            done.push(self.add(Op::Jump(0)));
            self.land(other);
        }
        done
    }

    /// Puts the value of a variable on the stack.
    pub(super) fn get(&mut self, name: Name) {
        let done = self.get_with(name);
        self.get_variable(name);
        self.land_all(done);
    }

    fn get_variable(&mut self, name: Name) {
        let Some((id, place, away)) = self.find(name) else {
            self.add(match name {
                words::UNDEFINED => Op::Undefined,
                words::THIS if self.is_module => Op::Undefined,
                words::THIS => Op::GlobalThis,
                words::NEW_TARGET => Op::Undefined,
                name => Op::GetGlobal(name),
            });
            return;
        };
        if self.kind(id) == Kind::Import {
            self.get_import(name);
            return;
        }
        match place {
            Place::Near(slot) => self.add(Op::Get(slot)),
            Place::Far(slot) => self.add(Op::GetFar(away, slot)),
            Place::Global => self.add(Op::GetGlobal(name)),
        };
        self.check(name, id);
    }

    fn get_import(&mut self, name: Name) {
        let import = self.imports.iter().find(|import| import.0 == name);
        let Some(&(_, all, from)) = import else {
            return;
        };
        self.get(all);
        if let Some(from) = from {
            self.add(Op::Member(from));
        }
    }

    /// Gives a variable the value on the stack.
    pub(super) fn set(&mut self, name: Name) {
        let mut done = Vec::new();
        for object in self.objects(name) {
            let other = self.ask_object(name, object);
            self.add(Op::Swap);
            self.add(Op::SetMember(name));
            self.add(Op::Pop);
            done.push(self.add(Op::Jump(0)));
            self.land(other);
        }
        self.set_from(name, self.open.len(), false);
        self.land_all(done);
    }

    /// The same for the first value, which "const" can have too.
    pub(super) fn start(&mut self, name: Name) {
        self.set_from(name, self.open.len(), true);
        self.set_ready(name);
    }

    fn set_from(&mut self, name: Name, from: usize, is_first: bool) {
        let Some((id, place, away)) = self.find_from(name, from) else {
            self.add(Op::SetGlobal(name));
            return;
        };
        let kind = self.kind(id);
        if !is_first {
            match kind {
                Kind::Const | Kind::Import => {
                    self.add(Op::FailConst(name));
                    return;
                }
                Kind::OwnName => {
                    self.add(Op::Pop);
                    return;
                }
                _ => {}
            }
        }
        let is_let = matches!(kind, Kind::Let | Kind::Const);
        // The scopes in between that were left out count too.
        let skipped = self.open[from..].iter();
        let away = away + skipped.filter(|open| open.shape.is_some()).count() as u16;
        self.add(match place {
            Place::Near(slot) => Op::Set(slot),
            Place::Far(slot) => Op::SetFar(away, slot),
            Place::Global if is_first && is_let => Op::StartLet(name),
            Place::Global => Op::SetGlobal(name),
        });
    }

    /// Old scripts see functions in blocks from everywhere in the function around.
    pub(super) fn set_outside(&mut self, name: Name) {
        let blocks = self
            .open
            .iter()
            .rev()
            .take_while(|open| self.scopes.list[open.id as usize].owner == Owner::Block);
        let from = self.open.len() - blocks.count();
        let found = self.find_from(name, from);
        if let Some((id, ..)) = found
            && id.0 + 1 == from
            && self.kind(id) == Kind::Var
        {
            self.add(Op::Copy);
            self.set_from(name, from, false);
        }
    }
}

/// Like `take_while`, but with the one that ends it.
trait Inclusive: Iterator + Sized {
    fn take_while_inclusive(
        self,
        is_good: impl Fn(&Self::Item) -> bool,
    ) -> impl Iterator<Item = Self::Item> {
        let mut is_done = false;
        self.take_while(move |item| {
            let is_here = !is_done;
            is_done |= !is_good(item);
            is_here
        })
    }
}

impl<I: Iterator> Inclusive for I {}

impl Builder {
    /// The place of a variable that is there from the start and can always change.
    pub(super) fn find_plain(&self, name: Name) -> Option<Place> {
        if !self.objects(name).is_empty() {
            return None;
        }
        let ((at, variable), place, _) = self.find(name)?;
        let is_plain = matches!(
            self.kind((at, variable)),
            Kind::Var | Kind::Parameter | Kind::Let
        );
        (is_plain && self.open[at].ready[variable as usize]).then_some(place)
    }

    /// The place of a variable of the innermost scope.
    pub(super) fn find_first(&self, at: u32) -> Place {
        let open = self.open.last();
        open.map_or(Place::Global, |open| open.places[at as usize])
    }

    pub(super) fn is_parameter(&self, id: (usize, u32)) -> bool {
        self.kind(id) == Kind::Parameter
    }

    /// Does the innermost scope have this variable?
    pub(super) fn has_inner(&self, name: Name) -> bool {
        let scope = self.open.last().map(|open| open.id);
        scope.is_some_and(|id| self.scopes.list[id as usize].find(name).is_some())
    }
}
