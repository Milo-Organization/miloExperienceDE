//! Ways out of loops, blocks and functions, which have to clean up first.

use super::Builder;
use crate::script::code::Op;
use crate::script::names::Name;
use alloc::vec::Vec;

/// Something that "break", "continue" or "return" can be in.
pub enum Exit {
    /// A loop, a "switch" or a block with a label.
    Place {
        labels: Vec<Name>,
        is_loop: bool,
        /// "break" without a label stops this.
        is_plain: bool,
        breaks: Vec<usize>,
        continues: Vec<usize>,
        depth: u32,
    },
    /// Errors go somewhere else in here.
    Try,
    /// Goes over an iterator, which wants to know when that ends early.
    Each { slot: u32, is_await: bool },
    /// Something has to run on the way out. The variables keep what comes after it.
    Finally {
        what: u32,
        value: u32,
        jumps: Vec<usize>,
        ways: Vec<Way>,
        depth: u32,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Return,
    /// To which exit, and is it "continue"?
    To(usize, bool),
}

/// What the variable of a "finally" says.
pub const GO_ON: i32 = 0;
pub const FAILED: i32 = 1;
const FIRST_WAY: i32 = 2;

impl Builder {
    pub(super) fn open_exit(&mut self, is_loop: bool, is_plain: bool) {
        let depth = self.depth();
        let labels = core::mem::take(&mut self.work.labels);
        self.work.exits.push(Exit::Place {
            labels,
            is_loop,
            is_plain,
            breaks: Vec::new(),
            continues: Vec::new(),
            depth,
        });
    }

    /// Lets all "continue" of the innermost loop go to the next step.
    pub(super) fn land_continues(&mut self) {
        if let Some(Exit::Place { continues, .. }) = self.work.exits.last_mut() {
            let continues = core::mem::take(continues);
            self.land_all(continues);
        }
    }

    /// The same for "break", which also ends it.
    pub(super) fn close_exit(&mut self) {
        if let Some(Exit::Place { breaks, .. }) = self.work.exits.pop() {
            self.land_all(breaks);
        }
    }

    /// "break" and "continue".
    pub(super) fn leave(&mut self, label: Option<Name>, is_continue: bool) {
        let target = self.work.exits.iter().rposition(|exit| match exit {
            Exit::Place {
                labels,
                is_loop,
                is_plain,
                ..
            } => match label {
                Some(label) => labels.contains(&label) && (*is_loop || !is_continue),
                None => *is_loop || (*is_plain && !is_continue),
            },
            _ => false,
        });
        match target {
            Some(target) => self.go(Way::To(target, is_continue)),
            None => {
                let text = self.names.add_str("Illegal break or continue statement");
                self.add(Op::FailType(text));
            }
        }
    }

    /// Goes a way, over everything that is between here and there. For "return",
    /// the value is on the stack.
    pub(super) fn go(&mut self, way: Way) {
        let stop = match way {
            Way::Return => 0,
            Way::To(target, _) => target + 1,
        };
        for at in (stop..self.work.exits.len()).rev() {
            match self.work.exits[at] {
                Exit::Place { .. } => {}
                Exit::Try => {
                    self.add(Op::EndTry);
                }
                Exit::Each { slot, is_await } => {
                    if is_await {
                        self.add(Op::EndEachAwait(slot));
                        self.wait();
                        self.add(Op::Pop);
                    } else {
                        self.add(Op::EndEach(slot));
                    }
                }
                Exit::Finally {
                    what, value, depth, ..
                } => {
                    if way == Way::Return {
                        self.add(Op::Set(value));
                    }
                    self.close_down_to(depth);
                    let Exit::Finally { ways, .. } = &mut self.work.exits[at] else {
                        return;
                    };
                    let known = ways.iter().position(|&other| other == way);
                    let number = known.unwrap_or_else(|| {
                        ways.push(way);
                        ways.len() - 1
                    });
                    self.add(Op::Int(FIRST_WAY + number as i32));
                    self.add(Op::Set(what));
                    let jump = self.add(Op::Jump(0));
                    if let Exit::Finally { jumps, .. } = &mut self.work.exits[at] {
                        jumps.push(jump);
                    }
                    return;
                }
            }
        }
        let Way::To(target, is_continue) = way else {
            self.add(Op::Return);
            return;
        };
        if let Exit::Place { depth, .. } = self.work.exits[target] {
            self.close_down_to(depth);
        }
        let jump = self.add(Op::Jump(0));
        if let Exit::Place {
            breaks, continues, ..
        } = &mut self.work.exits[target]
        {
            if is_continue { continues } else { breaks }.push(jump);
        }
    }

    fn close_down_to(&mut self, depth: u32) {
        let more = self.depth() - depth;
        if more > 0 {
            self.add(Op::CloseScopes(more));
        }
    }

    /// Goes on with whatever was happening before a "finally".
    pub(super) fn after_finally(&mut self, what: u32, value: u32, ways: &[Way]) {
        self.add(Op::Get(what));
        self.add(Op::Int(FAILED));
        let jump = self.add(Op::JumpIfNotSame(0));
        self.add(Op::Get(value));
        self.add(Op::Throw);
        self.land(jump);
        for (number, &way) in ways.iter().enumerate() {
            self.add(Op::Get(what));
            self.add(Op::Int(FIRST_WAY + number as i32));
            let jump = self.add(Op::JumpIfNotSame(0));
            if way == Way::Return {
                self.add(Op::Get(value));
            }
            self.go(way);
            self.land(jump);
        }
    }
}
