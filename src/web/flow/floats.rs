//! Boxes at the left or the right, with text flowing around them.

use crate::css::style::Side;
use alloc::vec::Vec;

struct Floating {
    is_left: bool,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[derive(Default)]
pub struct Floats {
    all: Vec<Floating>,
}

impl Floats {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Where the lowest one ends.
    pub fn bottom(&self) -> i32 {
        let bottoms = self.all.iter().map(|one| one.bottom);
        bottoms.max().unwrap_or(i32::MIN / 2)
    }

    /// Where those on one side or on both have ended.
    pub fn below(&self, side: Side) -> i32 {
        let counts = |one: &&Floating| match side {
            Side::None => false,
            Side::Left => one.is_left,
            Side::Right => !one.is_left,
            Side::Both => true,
        };
        let bottoms = self.all.iter().filter(counts).map(|one| one.bottom);
        bottoms.max().unwrap_or(i32::MIN / 2)
    }

    /// What is free between two sides, for something with a height.
    pub fn room(&self, y: i32, height: i32, sides: (i32, i32)) -> (i32, i32) {
        let bottom = y + height.max(1);
        let (mut left, mut right) = sides;
        for one in &self.all {
            if one.top < bottom && one.bottom > y {
                if one.is_left {
                    left = left.max(one.right);
                } else {
                    right = right.min(one.left);
                }
            }
        }
        (left, right)
    }

    /// The next place further down where there could be more room.
    pub fn next(&self, y: i32) -> Option<i32> {
        let bottoms = self.all.iter().map(|one| one.bottom);
        bottoms.filter(|bottom| *bottom > y).min()
    }

    /// Finds the highest place for a box, and keeps it.
    pub fn place(
        &mut self,
        is_left: bool,
        size: (i32, i32),
        y: i32,
        sides: (i32, i32),
    ) -> (i32, i32) {
        // It is never above one that came before.
        let mut y = self.all.iter().map(|one| one.top).fold(y, i32::max);
        let (left, right) = loop {
            let room = self.room(y, size.1, sides);
            if room.1 - room.0 >= size.0 || room == sides {
                break room;
            }
            match self.next(y) {
                Some(next) => y = next,
                None => break room,
            }
        };
        let x = if is_left { left } else { right - size.0 };
        if size.0 > 0 && size.1 > 0 {
            self.all.push(Floating {
                is_left,
                left: x,
                right: x + size.0,
                top: y,
                bottom: y + size.1,
            });
        }
        (x, y)
    }
}
