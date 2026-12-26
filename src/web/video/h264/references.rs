//! The pictures that others are made of: which ones to keep, and how slices choose them.

use super::frame::Frame;
use super::header::{Change, Header, Kind, Mark};
use alloc::sync::Arc;
use alloc::vec::Vec;

#[derive(Clone)]
struct Kept {
    frame: Arc<Frame>,
    number: u32,
    /// The same number, but smaller than that of the current picture.
    wrapped: i32,
    /// Another number, if it stays for long.
    long: Option<u32>,
}

/// A picture that a slice can choose.
#[derive(Clone)]
pub struct Choice {
    pub frame: Arc<Frame>,
    pub is_long: bool,
}

#[derive(Default)]
pub struct References {
    kept: Vec<Kept>,
}

impl References {
    pub fn clear(&mut self) {
        self.kept.clear();
    }

    /// The newest one, for when something is missing.
    pub fn newest(&self) -> Option<&Arc<Frame>> {
        let newest = self.kept.iter().max_by_key(|kept| kept.frame.id);
        newest.map(|kept| &kept.frame)
    }

    /// Puts the numbers in order for a picture with a number. They start over at `most`.
    pub fn number(&mut self, number: u32, most: u32) {
        for kept in &mut self.kept {
            kept.wrapped = kept.number as i32;
            if kept.number > number {
                kept.wrapped -= most as i32;
            }
        }
    }

    /// The pictures that a slice can choose from, for both lists.
    pub fn choices(&self, header: &Header, order: i32, most: u32) -> [Vec<Choice>; 2] {
        if header.kind == Kind::Own {
            return [Vec::new(), Vec::new()];
        }
        let mut lists: [Vec<&Kept>; 2] = [Vec::new(), Vec::new()];
        let short = || self.kept.iter().filter(|kept| kept.long.is_none());
        let mut long: Vec<&Kept> = self.kept.iter().filter(|k| k.long.is_some()).collect();
        long.sort_by_key(|kept| kept.long);
        if header.kind == Kind::Single {
            lists[0] = short().collect();
            lists[0].sort_by_key(|kept| -kept.wrapped);
            lists[0].extend(long);
        } else {
            let mut before: Vec<&Kept> = short().filter(|k| k.frame.order < order).collect();
            let mut after: Vec<&Kept> = short().filter(|k| k.frame.order >= order).collect();
            before.sort_by_key(|kept| -kept.frame.order);
            after.sort_by_key(|kept| kept.frame.order);
            lists[0] = [&before[..], &after, &long].concat();
            lists[1] = [&after[..], &before, &long].concat();
            let is_same = |(one, two): (&&Kept, &&Kept)| one.frame.id == two.frame.id;
            if lists[1].len() > 1 && lists[0].iter().zip(&lists[1]).all(is_same) {
                lists[1].swap(0, 1);
            }
        }
        core::array::from_fn(|at| {
            let mut list = core::mem::take(&mut lists[at]);
            let count = header.choices[at];
            list.truncate(count);
            self.change(&mut list, &header.changes[at], header.number, most, count);
            let mut choices: Vec<Choice> = list
                .into_iter()
                .map(|kept| Choice {
                    frame: kept.frame.clone(),
                    is_long: kept.long.is_some(),
                })
                .collect();
            // Streams that start in the middle can want something that is not there.
            if let Some(frame) = choices.first().map(|c| &c.frame).or(self.newest()).cloned() {
                let is_long = false;
                choices.resize_with(count, || Choice {
                    frame: frame.clone(),
                    is_long,
                });
            }
            choices
        })
    }

    /// Puts pictures in front, as the slice wants it.
    fn change<'a>(
        &'a self,
        list: &mut Vec<&'a Kept>,
        changes: &[Change],
        number: u32,
        most: u32,
        count: usize,
    ) {
        let (number, most) = (i64::from(number), i64::from(most));
        let mut guess = number;
        let mut at = 0;
        for change in changes {
            let found = match *change {
                Change::Back(step) | Change::Forward(step) => {
                    let step = i64::from(step);
                    let is_back = matches!(change, Change::Back(_));
                    guess = (guess + if is_back { -step } else { step }).rem_euclid(most);
                    let wanted = if guess > number { guess - most } else { guess };
                    let is_it = |k: &&Kept| k.long.is_none() && i64::from(k.wrapped) == wanted;
                    self.kept.iter().find(is_it)
                }
                Change::Long(long) => self.kept.iter().find(|kept| kept.long == Some(long)),
            };
            let Some(found) = found else {
                continue;
            };
            let place = at.min(list.len());
            list.insert(place, found);
            at = place + 1;
            let old = list[at..]
                .iter()
                .position(|kept| kept.frame.id == found.frame.id);
            if let Some(old) = old {
                list.remove(at + old);
            }
            list.truncate(count);
        }
    }

    /// Puts something in the place of pictures that are not there, as the film leaves out
    /// some on purpose.
    pub fn fill(&mut self, number: u32, most: usize) {
        let Some(frame) = self.newest().cloned() else {
            return;
        };
        self.make_room(most);
        self.kept.push(Kept {
            frame,
            number,
            wrapped: number as i32,
            long: None,
        });
    }

    /// Forgets the oldest ones until there is room for one more.
    fn make_room(&mut self, most: usize) {
        while self.kept.len() >= most.max(1) {
            let shorts = (0..self.kept.len()).filter(|&at| self.kept[at].long.is_none());
            let oldest = shorts.min_by_key(|&at| self.kept[at].wrapped);
            self.kept.remove(oldest.unwrap_or(0));
        }
    }

    /// Keeps a picture that is ready. `most` is how many there can be at once. Returns
    /// whether everything before it is forgotten.
    pub fn keep(&mut self, frame: Arc<Frame>, header: &Header, most: usize) -> bool {
        let mut own = Kept {
            frame,
            number: header.number,
            wrapped: header.number as i32,
            long: None,
        };
        if header.is_start {
            self.kept.clear();
            own.long = header.is_long.then_some(0);
        }
        let mut forgot_all = false;
        for mark in &header.marks {
            let wanted = |number: u32| header.number as i32 - number as i32;
            match *mark {
                Mark::ForgetShort(number) => {
                    let is_it = |k: &Kept| k.long.is_none() && k.wrapped == wanted(number);
                    self.kept.retain(|kept| !is_it(kept));
                }
                Mark::ForgetLong(long) => self.kept.retain(|kept| kept.long != Some(long)),
                Mark::MakeLong(number, long) => {
                    self.kept.retain(|kept| kept.long != Some(long));
                    let is_it = |k: &&mut Kept| k.long.is_none() && k.wrapped == wanted(number);
                    if let Some(kept) = self.kept.iter_mut().find(is_it) {
                        kept.long = Some(long);
                    }
                }
                Mark::MostLong(count) => {
                    self.kept.retain(|k| k.long.is_none_or(|long| long < count));
                }
                Mark::ForgetAll => {
                    self.kept.clear();
                    forgot_all = true;
                    (own.number, own.wrapped) = (0, 0);
                }
                Mark::KeepLong(long) => {
                    self.kept.retain(|kept| kept.long != Some(long));
                    own.long = Some(long);
                }
            }
        }
        self.make_room(most);
        self.kept.push(own);
        forgot_all
    }
}
