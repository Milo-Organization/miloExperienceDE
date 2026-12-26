//! Steps for functions.

use super::Builder;
use crate::script::code::Op;
use crate::script::names::words;
use crate::script::read::scopes::Kind;
use crate::script::read::tree::{Expression, Function, FunctionKind, Pattern};

impl Builder {
    /// Builds a function and leaves it on the stack.
    pub(super) fn function(&mut self, function: &Function) {
        let at = self.build_function(function, false);
        self.add(Op::Function(at));
    }

    /// Returns which code it is. A constructor can have to give fields to objects.
    pub(super) fn build_function(&mut self, function: &Function, has_fields: bool) -> u32 {
        let outer = core::mem::take(&mut self.work);
        let is_plain = |pattern: &Pattern| matches!(pattern, Pattern::Target(Expression::Name(_)));
        let count = function.parameters.len() as u32;
        let scope = &self.scopes.list[function.scope as usize];
        let is_used = scope.find(words::ARGUMENTS).is_some();
        let is_arrow = function.kind == FunctionKind::Arrow;
        let code = &mut self.work.code;
        code.name = function.name;
        code.parameters = count;
        let has_default = |(_, default): &(_, Option<_>)| default.is_some();
        let length = function.parameters.iter().position(has_default);
        code.length = length.map_or(count, |length| length as u32);
        code.wants_all = function.rest.is_some() || (is_used && !is_arrow);
        code.is_arrow = is_arrow;
        code.is_strict = function.is_strict;
        code.is_async = function.is_async;
        code.is_generator = function.is_generator;
        code.is_class = matches!(
            function.kind,
            FunctionKind::Constructor | FunctionKind::Derived
        );
        code.is_derived = function.kind == FunctionKind::Derived;
        let is_function = function.kind == FunctionKind::Plain;
        code.is_constructor =
            code.is_class || (is_function && !function.is_async && !function.is_generator);
        code.text = function.text;
        let wants_all = code.wants_all;
        code.variables = count + u32::from(wants_all);
        self.work.next = code.variables;
        // The first variables of the scope are the parameters, if those are simply
        // names. They stay where they are then.
        let simple = function.parameters.iter().zip(&scope.variables);
        let simple = simple.take_while(|((target, _), variable)| {
            matches!(target, Pattern::Target(Expression::Name(name)) if *name == variable.name)
        });
        let given = simple.count() as u32;
        self.open_scope(function.scope, given);
        self.start_values(function, has_fields);
        for (at, (target, default)) in function.parameters.iter().enumerate() {
            let at = at as u32;
            let is_there = at < given && matches!(self.find_first(at), super::Place::Near(_));
            if is_there && default.is_none() {
                continue;
            }
            self.add(Op::Get(at));
            self.take_part(target, default.as_ref(), is_plain(target));
        }
        if let Some(rest) = &function.rest {
            self.add(Op::Get(count));
            self.add(Op::RestOf(count));
            self.take_apart(rest, true);
        }
        if function.is_generator {
            self.add(Op::Start);
        }
        self.hoist(&function.body);
        self.statements(&function.body);
        self.add(Op::Undefined);
        self.end_function();
        self.close_scope();
        let work = core::mem::replace(&mut self.work, outer);
        self.codes.push(work.code);
        self.codes.len() as u32 - 1
    }

    /// Fills "this" and other variables that every function can have.
    fn start_values(&mut self, function: &Function, has_fields: bool) {
        let scope = &self.scopes.list[function.scope as usize];
        let has = |name| scope.find(name).is_some();
        let is_derived = function.kind == FunctionKind::Derived;
        let has_this = has(words::THIS);
        let own_name = function.has_own_name
            && scope
                .find(function.name)
                .is_some_and(|at| scope.variables[at as usize].kind == Kind::OwnName);
        let all = function.parameters.len() as u32;
        let list = [
            (has(words::SELF), Op::Own, words::SELF),
            (has(words::NEW_TARGET), Op::NewTarget, words::NEW_TARGET),
            (has(words::ARGUMENTS), Op::Given(all), words::ARGUMENTS),
            (has_this && !is_derived, Op::This, words::THIS),
        ];
        if function.kind != FunctionKind::Arrow {
            for (is_wanted, op, name) in list {
                // A parameter can have that name as well.
                let is_own = self
                    .find(name)
                    .is_some_and(|(id, ..)| self.is_parameter(id));
                if is_wanted && !is_own {
                    self.add(op);
                    self.start(name);
                }
            }
            if is_derived && has_this {
                self.set_late(words::THIS);
            }
        }
        if own_name {
            self.add(Op::Own);
            self.start(function.name);
        }
        if has_fields && !is_derived {
            self.add(Op::This);
            self.add(Op::Own);
            self.add(Op::StartFields);
            self.add(Op::Pop);
        }
    }

    /// The constructor of a class that has none.
    pub(super) fn default_constructor(&mut self, is_derived: bool, has_fields: bool) -> u32 {
        let outer = core::mem::take(&mut self.work);
        let code = &mut self.work.code;
        code.is_class = true;
        code.is_constructor = true;
        code.is_strict = true;
        code.is_derived = is_derived;
        code.wants_all = is_derived;
        code.variables = u32::from(is_derived);
        if is_derived {
            for op in [Op::Own, Op::NewTarget, Op::Get(0), Op::SuperCall, Op::Copy] {
                self.add(op);
            }
        } else {
            self.add(Op::Undefined);
            self.add(Op::This);
        }
        if has_fields {
            self.add(Op::Own);
            self.add(Op::StartFields);
        }
        self.add(Op::Pop);
        self.add(Op::Return);
        let work = core::mem::replace(&mut self.work, outer);
        self.codes.push(work.code);
        self.codes.len() as u32 - 1
    }
}
