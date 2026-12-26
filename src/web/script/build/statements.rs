//! Steps for statements.

use super::Builder;
use super::exits::{Exit, FAILED, GO_ON, Way};
use crate::script::code::Op;
use crate::script::names::words;
use crate::script::read::scopes::Owner;
use crate::script::read::tree::{Expression, Key, Pattern, Statement, Switch, Try, VariableKind};
use alloc::vec::Vec;

impl Builder {
    /// Functions are there before the first line of a block runs.
    pub(super) fn hoist(&mut self, body: &[Statement]) {
        for statement in body {
            let mut statement = statement;
            while let Statement::Label(_, inner) = statement {
                statement = inner;
            }
            let Statement::Function(function) = statement else {
                continue;
            };
            let name = function.name;
            self.function(function);
            let is_block = self
                .open
                .last()
                .is_some_and(|open| self.scopes.list[open.id as usize].owner == Owner::Block);
            if is_block && !self.work.code.is_strict {
                self.set_outside(name);
            }
            self.start(name);
        }
    }

    pub(super) fn block(&mut self, body: &[Statement]) {
        self.hoist(body);
        self.statements(body);
    }

    pub(super) fn statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Expression(expression) => self.run(expression),
            Statement::Variables(kind, list) => self.variables(*kind, list),
            Statement::Function(_) => {}
            Statement::Class(class) => {
                self.class(class);
                self.start(class.name);
            }
            Statement::Return(value) => {
                match value {
                    Some(value) => self.value(value),
                    None => {
                        self.add(Op::Undefined);
                    }
                }
                self.end_function();
            }
            Statement::If(test, then, other) => {
                let to_other = self.jump_if_not(test);
                self.statement(then);
                if let Some(other) = other {
                    let to_end = self.add(Op::Jump(0));
                    self.land_all(to_other);
                    self.statement(other);
                    self.land(to_end);
                } else {
                    self.land_all(to_other);
                }
            }
            Statement::For(each) => self.for_loop(each),
            Statement::ForEach(each) => self.for_each(each),
            Statement::While(test, body) => {
                self.open_exit(true, true);
                let start = self.here();
                let to_end = self.jump_if_not(test);
                self.statement(body);
                self.land_continues();
                self.add(Op::Jump(start));
                self.land_all(to_end);
                self.close_exit();
            }
            Statement::DoWhile(body, test) => {
                self.open_exit(true, true);
                let start = self.here();
                self.statement(body);
                self.land_continues();
                self.value(test);
                self.add(Op::JumpIf(start));
                self.close_exit();
            }
            Statement::Break(label) => self.leave(*label, false),
            Statement::Continue(label) => self.leave(*label, true),
            Statement::With(scope, object, body) => {
                self.value(object);
                self.in_scope(*scope, |builder| {
                    builder.set(words::WITH);
                    builder.statement(body);
                });
            }
            Statement::Throw(value, place) => {
                self.value(value);
                self.note(*place);
                self.add(Op::Throw);
            }
            Statement::Try(parts) => self.try_statement(parts),
            Statement::Switch(switch) => self.switch(switch),
            Statement::Block(scope, body) => self.in_scope(*scope, |builder| builder.block(body)),
            Statement::Label(name, body) => {
                self.work.labels.push(*name);
                let mut inner = &**body;
                while let Statement::Label(_, next) = inner {
                    inner = next;
                }
                let is_loop = matches!(
                    inner,
                    Statement::For(_)
                        | Statement::ForEach(_)
                        | Statement::While(..)
                        | Statement::DoWhile(..)
                        | Statement::Label(..)
                );
                if is_loop || matches!(**body, Statement::Label(..)) {
                    self.statement(body);
                } else {
                    self.open_exit(false, false);
                    self.statement(body);
                    self.close_exit();
                }
                self.work.labels.clear();
            }
            Statement::Field(key, value) => self.field(key, value.as_ref()),
        }
    }

    /// Ends the function with the value on the stack.
    pub(super) fn end_function(&mut self) {
        if self.work.code.is_derived {
            let jump = self.add(Op::JumpKeepIfObject(0));
            self.get(words::THIS);
            self.land(jump);
        }
        if self.work.code.is_async && self.work.code.is_generator {
            self.wait();
        }
        self.go(Way::Return);
    }

    fn field(&mut self, key: &Key, value: Option<&Expression>) {
        self.add(Op::This);
        if let Key::Computed(key) = key {
            self.value(key);
        }
        match value {
            Some(value) => self.value(value),
            None => {
                self.add(Op::Undefined);
            }
        }
        match key {
            Key::Name(name) => {
                let name = self.private(*name);
                self.add(Op::Put(name));
            }
            Key::Computed(_) => {
                self.add(Op::PutIndex);
            }
        }
        self.add(Op::Pop);
    }

    pub(super) fn variables(&mut self, kind: VariableKind, list: &[(Pattern, Option<Expression>)]) {
        for (target, value) in list {
            match value {
                Some(value) => self.value(value),
                None if kind == VariableKind::Var => continue,
                None => {
                    self.add(Op::Undefined);
                }
            }
            self.take_apart(target, kind != VariableKind::Var);
        }
    }

    fn try_statement(&mut self, parts: &Try) {
        let finally = parts.finally.as_ref().map(|finally| {
            let (what, value) = (self.hidden(), self.hidden());
            let depth = self.depth();
            self.work.exits.push(Exit::Finally {
                what,
                value,
                jumps: Vec::new(),
                ways: Vec::new(),
                depth,
            });
            let fails = self.add(Op::Try(0));
            self.work.exits.push(Exit::Try);
            (finally, what, value, fails)
        });
        if let Some((scope, target, body)) = &parts.catch {
            let fails = self.add(Op::Try(0));
            self.work.exits.push(Exit::Try);
            self.in_scope(parts.scope, |builder| builder.block(&parts.body));
            self.work.exits.pop();
            self.add(Op::EndTry);
            let to_end = self.add(Op::Jump(0));
            // The error is on the stack now.
            self.land(fails);
            self.in_scope(*scope, |builder| {
                match target {
                    Some(target) => builder.take_apart(target, true),
                    None => {
                        builder.add(Op::Pop);
                    }
                }
                builder.block(body);
            });
            self.land(to_end);
        } else {
            self.in_scope(parts.scope, |builder| builder.block(&parts.body));
        }
        let Some(((scope, body), what, value, fails)) = finally else {
            return;
        };
        self.work.exits.pop();
        let exit = self.work.exits.pop();
        self.add(Op::EndTry);
        self.add(Op::Int(GO_ON));
        self.add(Op::Set(what));
        let to_finally = self.add(Op::Jump(0));
        self.land(fails);
        self.add(Op::Set(value));
        self.add(Op::Int(FAILED));
        self.add(Op::Set(what));
        self.land(to_finally);
        let mut found = Vec::new();
        if let Some(Exit::Finally { jumps, ways, .. }) = exit {
            self.land_all(jumps);
            found = ways;
        }
        self.in_scope(*scope, |builder| builder.block(body));
        self.after_finally(what, value, &found);
    }

    fn switch(&mut self, switch: &Switch) {
        self.value(&switch.value);
        let next = self.work.next;
        let slot = self.hidden();
        self.add(Op::Set(slot));
        self.open_exit(false, true);
        self.in_scope(switch.scope, |builder| {
            if let Some(open) = builder.open.last_mut() {
                open.is_in_order = false;
            }
            for (_, body) in &switch.cases {
                builder.hoist(body);
            }
            let mut starts = Vec::new();
            for (test, _) in &switch.cases {
                starts.push(test.as_ref().map(|test| {
                    builder.add(Op::Get(slot));
                    builder.value(test);
                    builder.add(Op::Same);
                    builder.add(Op::JumpIf(0))
                }));
            }
            let otherwise = builder.add(Op::Jump(0));
            let mut has_default = false;
            for (start, (_, body)) in starts.into_iter().zip(&switch.cases) {
                has_default |= start.is_none();
                builder.land(start.unwrap_or(otherwise));
                builder.statements(body);
            }
            if !has_default {
                builder.land(otherwise);
            }
        });
        self.close_exit();
        self.work.next = next;
    }
}
