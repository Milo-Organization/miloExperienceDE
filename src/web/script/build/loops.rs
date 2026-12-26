//! Steps for loops.

use super::Builder;
use super::exits::Exit;
use crate::script::code::Op;
use crate::script::read::tree::{
    Binary, Each, Expression, For, ForEach, Statement, Unary, VariableKind,
};
use alloc::vec::Vec;

impl Builder {
    /// Works out a test and jumps if it is wrong. Returns the jumps.
    pub(super) fn jump_if_not(&mut self, test: &Expression) -> Vec<usize> {
        use crate::script::read::tree::Logic;
        match test {
            Expression::True => return Vec::new(),
            Expression::Logic(Logic::And, both) => {
                let mut jumps = self.jump_if_not(&both.0);
                jumps.extend(self.jump_if_not(&both.1));
                return jumps;
            }
            Expression::Unary(Unary::Not, inner) => {
                self.value(inner);
                return Vec::from([self.add(Op::JumpIf(0))]);
            }
            _ => {}
        }
        let jump = match test {
            Expression::Binary(Binary::Less, both) => {
                self.value(&both.0);
                self.value(&both.1);
                Op::JumpIfNotLess(0)
            }
            Expression::Binary(Binary::Same, both) => {
                self.value(&both.0);
                self.value(&both.1);
                Op::JumpIfNotSame(0)
            }
            _ => {
                self.value(test);
                Op::JumpIfNot(0)
            }
        };
        Vec::from([self.add(jump)])
    }

    pub(super) fn for_loop(&mut self, each: &For) {
        let labels = core::mem::take(&mut self.work.labels);
        self.in_scope(each.scope, |builder| {
            if let Some(start) = &each.start {
                builder.statement(start);
            }
            // Functions made in here keep the variables of their own round.
            let is_new = matches!(&each.start, Some(Statement::Variables(kind, _)) if *kind != VariableKind::Var);
            let is_renewed = is_new && builder.is_far();
            builder.work.labels = labels;
            builder.open_exit(true, true);
            let start = builder.here();
            let to_end = each.test.as_ref().map(|test| builder.jump_if_not(test));
            builder.statement(&each.body);
            builder.land_continues();
            if is_renewed {
                builder.add(Op::RenewScope);
            }
            if let Some(step) = &each.step {
                builder.run(step);
            }
            builder.add(Op::Jump(start));
            builder.land_all(to_end.unwrap_or_default());
            builder.close_exit();
        });
    }

    pub(super) fn for_each(&mut self, each: &ForEach) {
        let labels = core::mem::take(&mut self.work.labels);
        let next = self.work.next;
        let slot = self.hidden();
        self.hidden();
        self.value(&each.over);
        self.add(match each.kind {
            Each::In => Op::EachName(slot),
            Each::Of => Op::Each(slot),
            Each::AwaitOf => Op::EachAwait(slot),
        });
        // "break" lands behind the end of the iterator, because it ends that itself.
        self.work.labels = labels;
        self.open_exit(true, true);
        let start = self.here();
        self.add(Op::Next(slot));
        if each.kind == Each::AwaitOf {
            self.wait();
        }
        let to_end = self.add(Op::Answer(0));
        let has_end = each.kind != Each::In;
        let is_await = each.kind == Each::AwaitOf;
        let fails = has_end.then(|| {
            // "continue" must not end the iterator, so its place is inside.
            let place = self.work.exits.pop();
            self.work.exits.push(Exit::Each { slot, is_await });
            let fails = self.add(Op::Try(0));
            self.work.exits.push(Exit::Try);
            self.work.exits.extend(place);
            fails
        });
        self.in_scope(each.scope, |builder| {
            let is_new = each.variable.is_some_and(|kind| kind != VariableKind::Var);
            builder.take_apart(&each.target, is_new);
            builder.statement(&each.body);
        });
        if let Some(fails) = fails {
            // "continue" lands in front of the end of the "try", "break" goes over
            // all of it.
            self.land_continues();
            let place = self.work.exits.pop();
            self.add(Op::EndTry);
            self.add(Op::Jump(start));
            self.work.exits.pop();
            self.work.exits.pop();
            self.land(fails);
            self.add(Op::EndEachQuietly(slot));
            self.add(Op::Throw);
            self.work.exits.extend(place);
            self.land_breaks_early(slot, is_await);
        } else {
            self.land_continues();
            self.add(Op::Jump(start));
        }
        self.land(to_end);
        self.close_exit();
        self.work.next = next;
    }

    /// "break" in a loop over an iterator ends that first.
    fn land_breaks_early(&mut self, slot: u32, is_await: bool) {
        let Some(Exit::Place { breaks, .. }) = self.work.exits.last_mut() else {
            return;
        };
        let breaks = core::mem::take(breaks);
        if breaks.is_empty() {
            return;
        }
        self.land_all(breaks);
        self.add(Op::EndTry);
        if is_await {
            self.add(Op::EndEachAwait(slot));
            self.wait();
            self.add(Op::Pop);
        } else {
            self.add(Op::EndEach(slot));
        }
        let jump = self.add(Op::Jump(0));
        if let Some(Exit::Place { breaks, .. }) = self.work.exits.last_mut() {
            breaks.push(jump);
        }
    }

    /// Waits for the promise on the stack.
    pub(super) fn wait(&mut self) {
        self.add(Op::Await);
    }
}
