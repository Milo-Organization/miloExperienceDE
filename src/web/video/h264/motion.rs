//! Where blocks come from. Most of that is guessed from what is around them.

use super::frame::{Move, NONE};
use super::slice::Slice;
use super::work::{Spot, TURNS, Work};

/// There is no block, or it is not known yet.
const MISSING: i8 = -2;

/// The choice and the movement of a block.
type Near = (i8, Move);

/// A part of a large block, in blocks of four pixels.
#[derive(Clone, Copy)]
pub struct Part {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

const WHOLE: Part = Part {
    x: 0,
    y: 0,
    width: 4,
    height: 4,
};

/// The value in the middle.
fn median(values: [i16; 3]) -> i16 {
    let [one, two, three] = values;
    one.max(two).min(one.min(two).max(three))
}

impl Work {
    fn near(&self, list: usize, x: usize, y: usize) -> Near {
        let choice = self.frame.choices[list][y / 2 * 2 * self.width + x / 2];
        if choice < 0 {
            return (choice, [0; 2]);
        }
        (choice, self.frame.moves[list][y * 4 * self.width + x])
    }

    /// What is at the left, above, and above at the right. If the last one is missing, it
    /// is the one in the corner at the left.
    fn around(&self, spot: &Spot, list: usize, part: Part) -> [Near; 3] {
        let (x, y) = (spot.x * 4 + part.x, spot.y * 4 + part.y);
        let find = |is_there: bool, left: usize, right: usize, up: usize| {
            if is_there {
                self.near(list, x + right - left, y - up)
            } else {
                (MISSING, [0; 2])
            }
        };
        let (has_left, has_top) = (spot.left.is_some(), spot.top.is_some());
        let end = part.x + part.width;
        let has_right = match (end < 4, part.y > 0) {
            (true, true) => TURNS[part.y - 1][end] < TURNS[part.y][part.x],
            (true, false) => has_top,
            (false, true) => false,
            (false, false) => spot.right.is_some(),
        };
        let has_corner = match (part.x > 0, part.y > 0) {
            (true, true) => true,
            (true, false) => has_top,
            (false, true) => has_left,
            (false, false) => spot.corner.is_some(),
        };
        [
            find(part.x > 0 || has_left, 1, 0, 0),
            find(part.y > 0 || has_top, 0, 0, 1),
            if has_right {
                find(true, 0, part.width, 1)
            } else {
                find(has_corner, 1, 0, 1)
            },
        ]
    }

    /// Guesses the movement of a part that comes from a picture.
    pub fn guess(&self, spot: &Spot, list: usize, part: Part, choice: i8) -> Move {
        let near = self.around(spot, list, part);
        // Halves have a favorite.
        let favorite = match (part.width, part.height) {
            (4, 2) if part.y == 0 => Some(1),
            (4, 2) => Some(0),
            (2, 4) if part.x == 0 => Some(0),
            (2, 4) => Some(2),
            _ => None,
        };
        match favorite {
            Some(at) if near[at].0 == choice => near[at].1,
            _ => middle(near, choice),
        }
    }

    pub fn choose(&mut self, list: usize, spot: &Spot, quarter: usize, choice: i8, source: u32) {
        let (x, y) = (spot.x * 2 + quarter % 2, spot.y * 2 + quarter / 2);
        let at = y * 2 * self.width + x;
        self.frame.choices[list][at] = choice;
        self.frame.sources[list][at] = source;
    }

    pub fn set_move(&mut self, list: usize, spot: &Spot, part: Part, value: Move) {
        let stride = 4 * self.width;
        let start = (spot.y * 4 + part.y) * stride + spot.x * 4 + part.x;
        for row in 0..part.height {
            self.frame.moves[list][start + row * stride..][..part.width].fill(value);
        }
    }

    /// The movement of a block that is left out, if it comes from the newest picture.
    pub fn skip(&mut self, slice: &Slice, spot: &Spot) {
        let [left, top, _] = self.around(spot, 0, WHOLE);
        let is_still = |near: Near| near.0 == MISSING || near == (0, [0; 2]);
        let value = if is_still(left) || is_still(top) {
            [0; 2]
        } else {
            self.guess(spot, 0, WHOLE, 0)
        };
        let source = slice.choices[0][0].frame.id;
        for quarter in 0..4 {
            self.choose(0, spot, quarter, 0, source);
        }
        self.set_move(0, spot, WHOLE, value);
    }

    /// Takes the movement of quarters from what is around, or from another picture.
    pub fn direct(&mut self, slice: &Slice, spot: &Spot, quarters: [bool; 4]) {
        if slice.header.is_direct_spatial {
            self.direct_spatial(slice, spot, quarters);
        } else {
            self.direct_temporal(slice, spot, quarters);
        }
    }

    /// The blocks of a quarter: where they are, and where to look for them in the other
    /// picture.
    fn pieces(slice: &Slice, quarter: usize) -> impl Iterator<Item = (Part, usize, usize)> {
        let is_wide = slice.film.is_direct_wide;
        let (left, top) = (quarter % 2, quarter / 2);
        (0..if is_wide { 1 } else { 4 }).map(move |at| {
            let size = if is_wide { 2 } else { 1 };
            let (x, y) = (left * 2 + at % 2, top * 2 + at / 2);
            let part = Part {
                x,
                y,
                width: size,
                height: size,
            };
            // Only the corners count for large ones.
            if is_wide {
                (part, left * 3, top * 3)
            } else {
                (part, x, y)
            }
        })
    }

    fn direct_spatial(&mut self, slice: &Slice, spot: &Spot, quarters: [bool; 4]) {
        let mut found = [0, 1].map(|list| {
            let near = self.around(spot, list, WHOLE);
            // The lowest one that is not below zero.
            let choice = near.iter().map(|near| near.0 as u8).min().unwrap_or(0) as i8;
            if choice < 0 {
                (NONE, [0; 2])
            } else {
                (choice, middle(near, choice))
            }
        });
        if found[0].0 < 0 && found[1].0 < 0 {
            found = [(0, [0; 2]); 2];
        }
        let other = &slice.choices[1][0];
        let frame = &other.frame;
        for quarter in (0..4).filter(|&quarter| quarters[quarter]) {
            for (list, &(choice, _)) in found.iter().enumerate() {
                let source = usize::try_from(choice).ok();
                let source = source.and_then(|at| slice.choices[list].get(at));
                let source = source.map_or(0, |choice| choice.frame.id);
                self.choose(list, spot, quarter, choice, source);
            }
            for (part, x, y) in Self::pieces(slice, quarter) {
                let (x, y) = (spot.x * 4 + x, spot.y * 4 + y);
                let (at, wide) = (y * 4 * self.width + x, y / 2 * 2 * self.width + x / 2);
                // If the same place stands still in the other picture, it does here, too.
                let list = usize::from(frame.choices[0][wide] < 0);
                let is_still = !other.is_long
                    && frame.choices[list][wide] == 0
                    && frame.moves[list][at]
                        .iter()
                        .all(|step| (-1..=1).contains(step));
                for (list, &(choice, value)) in found.iter().enumerate() {
                    if choice >= 0 {
                        let value = if choice == 0 && is_still {
                            [0; 2]
                        } else {
                            value
                        };
                        self.set_move(list, spot, part, value);
                    }
                }
            }
        }
    }

    fn direct_temporal(&mut self, slice: &Slice, spot: &Spot, quarters: [bool; 4]) {
        let frame = &slice.choices[1][0].frame;
        for quarter in (0..4).filter(|&quarter| quarters[quarter]) {
            for (part, x, y) in Self::pieces(slice, quarter) {
                let (x, y) = (spot.x * 4 + x, spot.y * 4 + y);
                let (at, wide) = (y * 4 * self.width + x, y / 2 * 2 * self.width + x / 2);
                let list = usize::from(frame.choices[0][wide] < 0);
                let (mut choice, mut value) = (0, [0; 2]);
                if frame.choices[list][wide] >= 0 {
                    // It comes from the same picture as that place in the other one.
                    let source = frame.sources[list][wide];
                    let is_it = |choice: &super::references::Choice| choice.frame.id == source;
                    choice = slice.choices[0].iter().position(is_it).unwrap_or(0);
                    value = frame.moves[list][at];
                }
                let (first, second) = match slice.time(choice) {
                    Some(time) => {
                        let first = value.map(|step| ((time * i32::from(step) + 128) >> 8) as i16);
                        let rest = [0, 1].map(|at: usize| first[at].wrapping_sub(value[at]));
                        (first, rest)
                    }
                    None => (value, [0; 2]),
                };
                let source = slice.choices[0][choice].frame.id;
                self.choose(0, spot, quarter, choice as i8, source);
                self.choose(1, spot, quarter, 0, frame.id);
                self.set_move(0, spot, part, first);
                self.set_move(1, spot, part, second);
            }
        }
    }
}

/// Guesses a movement from those around.
fn middle(near: [Near; 3], choice: i8) -> Move {
    let [left, top, right] = near;
    if top.0 == MISSING && right.0 == MISSING && left.0 != MISSING {
        return left.1;
    }
    let mut same = near.iter().filter(|near| near.0 == choice);
    if let (Some(only), None) = (same.next(), same.next()) {
        return only.1;
    }
    [0, 1].map(|at: usize| median([left.1[at], top.1[at], right.1[at]]))
}
