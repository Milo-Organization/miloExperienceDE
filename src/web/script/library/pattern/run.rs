//! Looks for a pattern in a text.

use super::read::{One, Program, Step, fold};
use crate::script::library::texts::point;
use alloc::vec::Vec;

/// A group that found nothing.
pub const NOWHERE: usize = usize::MAX;

/// Patterns that try more than this do not end in any useful time.
const MOST_STEPS: usize = 40_000_000;

/// What to do when a way fails.
enum Back {
    /// Go on there.
    Try(usize, usize),
    /// Put an old place back.
    Slot(usize, usize),
    /// A run gives back one character after the other, down to a place.
    Shorter(usize, usize, usize),
    /// A run takes one more. How often it still can is in there.
    Longer(usize, usize, u32),
}

struct Runner<'a> {
    program: &'a Program,
    text: &'a [u16],
    slots: Vec<usize>,
    back: Vec<Back>,
    left: usize,
}

/// Returns where all groups start and end.
pub fn find(program: &Program, text: &[u16], from: usize, is_sticky: bool) -> Option<Vec<usize>> {
    let mut runner = Runner {
        program,
        text,
        slots: Vec::new(),
        back: Vec::new(),
        left: MOST_STEPS,
    };
    // Most places do not start with the right letter.
    let first = match program.steps.first() {
        Some(&Step::One(One::Char(c @ 0..0xD800), false)) => Some(c as u16),
        _ => None,
    };
    let mut at = from;
    while at <= text.len() {
        if let (Some(first), false) = (first, is_sticky) {
            at += text[at..].iter().position(|&unit| unit == first)?;
        }
        runner.slots.clear();
        runner.slots.resize(program.slots as usize, NOWHERE);
        runner.back.clear();
        if let Some(end) = runner.run(0, at) {
            runner.slots[0] = at;
            runner.slots[1] = end;
            runner.slots.truncate(program.groups as usize * 2);
            return Some(runner.slots);
        }
        if is_sticky || runner.left == 0 {
            return None;
        }
        at += if program.flags.is_unicode() && at < text.len() {
            point(text, at).1
        } else {
            1
        };
    }
    None
}

fn ends_line(unit: u16) -> bool {
    matches!(unit, 10 | 13 | 0x2028 | 0x2029)
}

impl Runner<'_> {
    fn set(&mut self, slot: usize, place: usize) {
        self.back.push(Back::Slot(slot, self.slots[slot]));
        self.slots[slot] = place;
    }

    fn fits(&self, one: One, c: u32) -> bool {
        match one {
            One::Char(wanted) => c == wanted,
            One::Fold(wanted) => c == wanted || fold(c) == wanted,
            One::Any => !matches!(c, 10 | 13 | 0x2028 | 0x2029),
            One::All => true,
            One::Set(set) => self.program.sets[set as usize].has(c),
        }
    }

    /// Reads one character forwards. Returns the place after it if it fits.
    fn one(&self, one: One, at: usize) -> Option<usize> {
        let &unit = self.text.get(at)?;
        let (c, size) = if self.program.flags.is_unicode() {
            point(self.text, at)
        } else {
            (u32::from(unit), 1)
        };
        self.fits(one, c).then_some(at + size)
    }

    fn one_behind(&self, one: One, at: usize) -> Option<usize> {
        let mut at = at.checked_sub(1)?;
        if self.program.flags.is_unicode() && at > 0 && point(self.text, at - 1).1 == 2 {
            at -= 1;
            return self.fits(one, point(self.text, at).0).then_some(at);
        }
        self.fits(one, u32::from(self.text[at])).then_some(at)
    }

    fn is_word(&self, at: Option<usize>) -> bool {
        let unit = at.and_then(|at| self.text.get(at));
        unit.is_some_and(|&unit| {
            u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    }

    /// The same text as in a group.
    fn again(&self, group: usize, at: usize, is_behind: bool) -> Option<usize> {
        let (start, end) = (self.slots[group * 2], self.slots[group * 2 + 1]);
        if start == NOWHERE || end == NOWHERE {
            return Some(at);
        }
        let wanted = &self.text[start..end];
        let from = if is_behind {
            at.checked_sub(wanted.len())?
        } else {
            at
        };
        let found = self.text.get(from..from + wanted.len())?;
        let is_same = if self.program.flags.ignores_case {
            let mut both = found.iter().zip(wanted);
            both.all(|(&a, &b)| fold(u32::from(a)) == fold(u32::from(b)))
        } else {
            found == wanted
        };
        is_same.then_some(if is_behind { from } else { from + wanted.len() })
    }

    /// Runs steps up to the end. Returns the place in the text then.
    fn run(&mut self, start: usize, from: usize) -> Option<usize> {
        let floor = self.back.len();
        let (mut step, mut at) = (start, from);
        loop {
            if self.left == 0 {
                self.back.truncate(floor);
                return None;
            }
            self.left -= 1;
            let next = match self.program.steps[step] {
                Step::Found => return Some(at),
                Step::One(one, false) => self.one(one, at),
                Step::One(one, true) => self.one_behind(one, at),
                Step::Run {
                    one,
                    least,
                    most,
                    is_greedy,
                } => self.repeat(one, least, most, is_greedy, step, at),
                Step::Try(other) => {
                    self.back.push(Back::Try(other as usize, at));
                    Some(at)
                }
                Step::TryLater(other) => {
                    self.back.push(Back::Try(step + 1, at));
                    step = other as usize;
                    continue;
                }
                Step::Jump(to) => {
                    step = to as usize;
                    continue;
                }
                Step::Save(slot) => {
                    self.set(slot as usize, at);
                    Some(at)
                }
                Step::Forget(first, last) => {
                    for slot in first as usize * 2..last as usize * 2 {
                        if self.slots[slot] != NOWHERE {
                            self.set(slot, NOWHERE);
                        }
                    }
                    Some(at)
                }
                Step::Start => {
                    let is_line =
                        self.program.flags.is_many && at > 0 && ends_line(self.text[at - 1]);
                    (at == 0 || is_line).then_some(at)
                }
                Step::End => {
                    let is_line = self.program.flags.is_many
                        && self.text.get(at).is_some_and(|&unit| ends_line(unit));
                    (at == self.text.len() || is_line).then_some(at)
                }
                Step::Edge(is_wanted) => {
                    let is_edge = self.is_word(at.checked_sub(1)) != self.is_word(Some(at));
                    (is_edge == is_wanted).then_some(at)
                }
                Step::Again(group, is_behind) => self.again(group as usize, at, is_behind),
                Step::Look { end, is_not } => {
                    let height = self.back.len();
                    let is_found = self.run(step + 1, at).is_some();
                    if is_not {
                        // Groups in there never count.
                        while self.back.len() > height {
                            if let Some(Back::Slot(slot, old)) = self.back.pop() {
                                self.slots[slot] = old;
                            }
                        }
                    } else {
                        // Only one way through it counts.
                        let rest = self.back.split_off(height);
                        let slots = rest.into_iter();
                        self.back
                            .extend(slots.filter(|back| matches!(back, Back::Slot(..))));
                    }
                    if is_found != is_not {
                        step = end as usize;
                        continue;
                    }
                    None
                }
                Step::SetCount(count) => {
                    self.set(count as usize, 0);
                    self.set(count as usize + 1, NOWHERE);
                    Some(at)
                }
                Step::Loop {
                    count,
                    least,
                    most,
                    is_greedy,
                    end,
                } => {
                    let done = self.slots[count as usize];
                    let is_stuck = self.slots[count as usize + 1] == at && done > least as usize;
                    if done < least as usize {
                        self.set(count as usize + 1, at);
                        Some(at)
                    } else if done >= most as usize || is_stuck {
                        step = end as usize;
                        continue;
                    } else if is_greedy {
                        self.back.push(Back::Try(end as usize, at));
                        self.set(count as usize + 1, at);
                        Some(at)
                    } else {
                        self.back.push(Back::Slot(
                            count as usize + 1,
                            self.slots[count as usize + 1],
                        ));
                        self.back.push(Back::Try(step + 1, at));
                        self.slots[count as usize + 1] = at;
                        step = end as usize;
                        continue;
                    }
                }
                Step::Next(count, head) => {
                    let done = self.slots[count as usize];
                    self.set(count as usize, done + 1);
                    step = head as usize;
                    continue;
                }
            };
            if let Some(next) = next {
                (step, at) = (step + 1, next);
                continue;
            }
            (step, at) = self.go_back(floor)?;
        }
    }

    /// Finds the last place with another way.
    fn go_back(&mut self, floor: usize) -> Option<(usize, usize)> {
        while self.back.len() > floor {
            match self.back.pop()? {
                Back::Slot(slot, old) => self.slots[slot] = old,
                Back::Try(step, at) => return Some((step, at)),
                Back::Shorter(step, low, high) => {
                    let mut place = high - 1;
                    let is_pair = self.program.flags.is_unicode()
                        && place > low
                        && point(self.text, place - 1).1 == 2;
                    place -= usize::from(is_pair);
                    if place > low {
                        self.back.push(Back::Shorter(step, low, place));
                    }
                    return Some((step + 1, place));
                }
                Back::Longer(step, at, left) => {
                    let Step::Run { one, .. } = self.program.steps[step] else {
                        continue;
                    };
                    if let Some(next) = self.one(one, at) {
                        if left > 1 {
                            self.back.push(Back::Longer(step, next, left - 1));
                        }
                        return Some((step + 1, next));
                    }
                }
            }
        }
        None
    }

    fn repeat(
        &mut self,
        one: One,
        least: u32,
        most: u32,
        is_greedy: bool,
        step: usize,
        mut at: usize,
    ) -> Option<usize> {
        for _ in 0..least {
            at = self.one(one, at)?;
        }
        if !is_greedy {
            if most > least {
                self.back.push(Back::Longer(step, at, most - least));
            }
            return Some(at);
        }
        let low = at;
        let mut left = most - least;
        while left > 0
            && let Some(next) = self.one(one, at)
        {
            at = next;
            left -= 1;
        }
        self.left = self.left.saturating_sub((at - low) / 8);
        if at > low {
            self.back.push(Back::Shorter(step, low, at));
        }
        Some(at)
    }
}
