//! Smooths the edges between blocks, which one can see otherwise.

use super::lossy::Planes;
use super::predict::Plane;

#[derive(Clone, Copy, Default)]
pub struct Strength {
    /// How much both sides of an edge can differ. Real edges differ more, and
    /// stay as they are.
    limit: i32,
    inner_limit: i32,
    /// With larger differences than this, only the pixels at the edge change.
    busy: i32,
    /// The edges between the small blocks in a square are smooth, too.
    pub has_inner: bool,
}

impl Strength {
    pub fn new(level: i32, sharpness: i32) -> Self {
        if level == 0 {
            return Self::default();
        }
        let mut inner_limit = level;
        if sharpness > 0 {
            inner_limit >>= if sharpness > 4 { 2 } else { 1 };
            inner_limit = inner_limit.min(9 - sharpness);
        }
        let inner_limit = inner_limit.max(1);
        Self {
            limit: 2 * level + inner_limit,
            inner_limit,
            busy: match level {
                40.. => 2,
                15.. => 1,
                _ => 0,
            },
            has_inner: false,
        }
    }
}

/// The pixels on both sides of an edge, as seen from it.
struct Edge<'a> {
    pixels: &'a mut [u8],
    /// The first pixel after the edge.
    at: usize,
    /// To the next pixel away from the edge.
    step: usize,
}

impl Edge<'_> {
    /// Negative places are before the edge.
    fn get(&self, place: isize) -> i32 {
        self.pixels[self.at.wrapping_add_signed(place * self.step as isize)].into()
    }

    fn add(&mut self, place: isize, change: i32) {
        let at = self.at.wrapping_add_signed(place * self.step as isize);
        self.pixels[at] = (i32::from(self.pixels[at]) + change).clamp(0, 255) as u8;
    }

    fn difference(&self, one: isize, two: isize) -> i32 {
        (self.get(one) - self.get(two)).abs()
    }

    fn is_soft(&self, limit: i32) -> bool {
        4 * self.difference(-1, 0) + self.difference(-2, 1) <= 2 * limit + 1
    }

    /// Changes one pixel on each side, and returns how much.
    fn change_two(&mut self, change: i32) -> i32 {
        let after = ((change + 4) >> 3).clamp(-16, 15);
        self.add(-1, ((change + 3) >> 3).clamp(-16, 15));
        self.add(0, -after);
        after
    }

    fn outer(&self) -> i32 {
        (self.get(-2) - self.get(1)).clamp(-128, 127)
    }

    fn step_over(&self) -> i32 {
        3 * (self.get(0) - self.get(-1))
    }

    fn smooth_simple(&mut self, limit: i32) {
        if self.is_soft(limit) {
            self.change_two(self.step_over() + self.outer());
        }
    }

    fn smooth(&mut self, limit: i32, strength: &Strength, is_inner: bool) {
        let neighbors = [(-4, -3), (-3, -2), (-2, -1), (3, 2), (2, 1), (1, 0)];
        let most = strength.inner_limit;
        let is_flat = |(one, two)| self.difference(one, two) <= most;
        if !self.is_soft(limit) || !neighbors.into_iter().all(is_flat) {
            return;
        }
        let busy = strength.busy;
        if self.difference(-2, -1) > busy || self.difference(1, 0) > busy {
            self.change_two(self.step_over() + self.outer());
        } else if is_inner {
            let change = (self.change_two(self.step_over()) + 1) >> 1;
            self.add(-2, change);
            self.add(1, -change);
        } else {
            let change = (self.step_over() + self.outer()).clamp(-128, 127);
            for (place, part) in [(0, 27), (1, 18), (2, 9)] {
                let change = (part * change + 63) >> 7;
                self.add(-1 - place, change);
                self.add(place, -change);
            }
        }
    }
}

/// Smooths the edges of one square of a plane, first those that go up and down.
fn smooth_plane(
    plane: &mut Plane,
    (x, y): (usize, usize),
    size: usize,
    strength: &Strength,
    is_simple: bool,
) {
    let start = plane.at(x * size, y * size);
    let stride = plane.stride;
    for (is_first, step, along) in [(x == 0, 1, stride), (y == 0, stride, 1)] {
        for place in (0..size).step_by(4) {
            let is_inner = place > 0;
            if (is_inner && !strength.has_inner) || (!is_inner && is_first) {
                continue;
            }
            let limit = strength.limit + if is_inner { 0 } else { 4 };
            for pixel in 0..size {
                let mut edge = Edge {
                    at: start + place * step + pixel * along,
                    pixels: &mut plane.pixels,
                    step,
                };
                if is_simple {
                    edge.smooth_simple(limit);
                } else {
                    edge.smooth(limit, strength, is_inner);
                }
            }
        }
    }
}

/// Smooths one square of a picture. The ones before it have to be done.
pub fn smooth(planes: &mut Planes, x: usize, y: usize, strength: &Strength, is_simple: bool) {
    if strength.limit == 0 {
        return;
    }
    smooth_plane(&mut planes.luma, (x, y), 16, strength, is_simple);
    if !is_simple {
        smooth_plane(&mut planes.blue, (x, y), 8, strength, false);
        smooth_plane(&mut planes.red, (x, y), 8, strength, false);
    }
}
