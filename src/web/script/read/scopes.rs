//! Which variables there are, and which of them functions inside use too.

use super::tree::VariableKind;
use crate::script::names::{Name, words};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

pub type ScopeId = u32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Var,
    /// Something that a function gets.
    Parameter,
    Let,
    Const,
    /// The name of a function that only the function itself knows. Changing it
    /// does nothing.
    OwnName,
    /// Something from another module.
    Import,
}

impl From<VariableKind> for Kind {
    fn from(kind: VariableKind) -> Self {
        match kind {
            VariableKind::Var => Self::Var,
            VariableKind::Let => Self::Let,
            VariableKind::Const => Self::Const,
        }
    }
}

pub struct Variable {
    pub name: Name,
    pub kind: Kind,
    /// A function inside of this one uses it, so it has to live on its own.
    pub is_shared: bool,
}

/// What a scope belongs to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Owner {
    /// The variables of a script are there for all other scripts.
    Script,
    Module,
    Function,
    /// An arrow function has no "this" of its own.
    Arrow,
    Block,
}

pub struct Scope {
    pub parent: Option<ScopeId>,
    pub owner: Owner,
    pub variables: Vec<Variable>,
    places: BTreeMap<Name, u32>,
    /// Names that something in here uses, and whether that is another function.
    uses: BTreeMap<Name, bool>,
}

impl Scope {
    pub fn find(&self, name: Name) -> Option<u32> {
        self.places.get(&name).copied()
    }
}

/// How many scopes there were, to go back to that.
#[derive(Clone, Copy)]
pub struct Mark(usize, Option<ScopeId>);

#[derive(Default)]
pub struct Scopes {
    pub list: Vec<Scope>,
    now: Option<ScopeId>,
}

impl Scopes {
    pub fn open(&mut self, owner: Owner) -> ScopeId {
        let id = self.list.len() as ScopeId;
        self.list.push(Scope {
            parent: self.now,
            owner,
            variables: Vec::new(),
            places: BTreeMap::new(),
            uses: BTreeMap::new(),
        });
        self.now = Some(id);
        id
    }

    /// Opens the scope of a "with". Its only variable is the object, and functions
    /// inside always find it.
    pub fn open_with(&mut self) -> ScopeId {
        let id = self.open(Owner::Block);
        let scope = self.now();
        scope.places.insert(words::WITH, 0);
        scope.variables.push(Variable {
            name: words::WITH,
            kind: Kind::Var,
            is_shared: true,
        });
        id
    }

    pub fn now(&mut self) -> &mut Scope {
        let now = self.now.unwrap_or(0);
        &mut self.list[now as usize]
    }

    pub fn use_name(&mut self, name: Name) {
        self.now().uses.entry(name).or_insert(false);
    }

    /// Adds a variable. Returns whether that is fine.
    pub fn declare(&mut self, name: Name, kind: Kind) -> bool {
        let mut id = self.now.unwrap_or(0);
        if kind == Kind::Var {
            while self.list[id as usize].owner == Owner::Block {
                id = self.list[id as usize].parent.unwrap_or(0);
            }
        }
        let scope = &mut self.list[id as usize];
        if let Some(&place) = scope.places.get(&name) {
            let old = &mut scope.variables[place as usize];
            if old.kind == Kind::OwnName {
                old.kind = kind;
                return true;
            }
            let is_old = |kind| matches!(kind, Kind::Var | Kind::Parameter);
            return is_old(old.kind) && is_old(kind);
        }
        let place = scope.variables.len() as u32;
        scope.places.insert(name, place);
        scope.variables.push(Variable {
            name,
            kind,
            is_shared: false,
        });
        true
    }

    /// Ends the scope that is open. All its names are known now.
    pub fn close(&mut self) {
        let Some(id) = self.now else {
            return;
        };
        let scope = &mut self.list[id as usize];
        let uses = core::mem::take(&mut scope.uses);
        let is_function = matches!(scope.owner, Owner::Function | Owner::Arrow);
        self.now = scope.parent;
        if scope.owner == Owner::Module {
            // Other modules can use all of these.
            let variables = scope.variables.iter_mut();
            variables.for_each(|variable| variable.is_shared = true);
        }
        let mut rest = Vec::new();
        for (name, is_far) in uses {
            let own = matches!(
                name,
                words::THIS | words::ARGUMENTS | words::NEW_TARGET | words::SELF
            );
            if own && scope.owner == Owner::Function && !scope.places.contains_key(&name) {
                // Every function has these, but only if something wants them.
                let place = scope.variables.len() as u32;
                scope.places.insert(name, place);
                scope.variables.push(Variable {
                    name,
                    kind: Kind::Var,
                    is_shared: false,
                });
            }
            match scope.places.get(&name) {
                Some(&place) => scope.variables[place as usize].is_shared |= is_far,
                None => rest.push((name, is_far || is_function)),
            }
        }
        if let Some(parent) = self.now {
            let parent = &mut self.list[parent as usize];
            for (name, is_far) in rest {
                *parent.uses.entry(name).or_insert(false) |= is_far;
            }
        }
    }

    /// Goes into a scope that was left with `leave_open`.
    pub fn enter(&mut self, scope: ScopeId) {
        self.now = Some(scope);
    }

    /// Goes to the scope around this one, which can still be entered again.
    pub fn leave_open(&mut self) {
        self.now = self.now().parent;
    }

    pub fn mark(&self) -> Mark {
        Mark(self.list.len(), self.now)
    }

    /// Forgets all scopes since a mark. Names that were used stay, which at worst
    /// makes a variable live longer.
    pub fn go_back(&mut self, mark: Mark) {
        self.list.truncate(mark.0);
        self.now = mark.1;
    }

    /// Is this in a function of its own, where "return" makes sense?
    pub fn is_in_function(&self) -> bool {
        let mut id = self.now;
        while let Some(scope) = id.map(|id| &self.list[id as usize]) {
            match scope.owner {
                Owner::Block => id = scope.parent,
                Owner::Script | Owner::Module => return false,
                Owner::Function | Owner::Arrow => return true,
            }
        }
        false
    }
}
