//! Hides the edges between blocks, after a picture is ready.

use super::frame::Frame;
use super::read::color_quant;
use super::work::{Info, Work};

/// What a slice says about its edges.
#[derive(Clone, Copy, Default)]
pub struct Style {
    pub smoothing: u32,
    pub offsets: [i32; 2],
    pub color_quants: [i32; 2],
}

/// How large a step can be that is not from the film itself, from the 16th quantizer on.
const STEPS: [u8; 36] = [
    4, 4, 5, 6, 7, 8, 9, 10, 12, 13, 15, 17, 20, 22, 25, 28, 32, 36, 40, 45, 50, 56, 63, 71, 80,
    90, 101, 113, 127, 144, 162, 182, 203, 226, 255, 255,
];
/// The same for pixels on one side.
const SIDES: [u8; 36] = [
    2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14,
    15, 15, 16, 16, 17, 17, 18, 18,
];
/// How much a pixel can change for the three weaker strengths, from the 17th on.
const CHANGES: [[u8; 3]; 35] = [
    [0, 0, 1],
    [0, 0, 1],
    [0, 0, 1],
    [0, 0, 1],
    [0, 1, 1],
    [0, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 2],
    [1, 1, 2],
    [1, 1, 2],
    [1, 1, 2],
    [1, 2, 3],
    [1, 2, 3],
    [2, 2, 3],
    [2, 2, 4],
    [2, 3, 4],
    [2, 3, 4],
    [3, 3, 5],
    [3, 4, 6],
    [3, 4, 6],
    [4, 5, 7],
    [4, 5, 8],
    [4, 6, 9],
    [5, 7, 10],
    [6, 8, 11],
    [6, 8, 13],
    [7, 10, 14],
    [8, 11, 16],
    [9, 12, 18],
    [10, 13, 20],
    [11, 15, 23],
    [13, 17, 25],
];

/// Where an edge is, and which way it goes.
#[derive(Clone, Copy)]
struct Edge {
    /// The first pixel after the edge.
    start: usize,
    /// How far it is to the next pixel across the edge.
    across: usize,
    /// The same along the edge.
    along: usize,
    /// How many pixels each of the four strengths is for.
    length: usize,
}

/// Which steps to smooth.
struct Limits {
    step: i32,
    side: i32,
    changes: [u8; 3],
}

impl Limits {
    fn new(quant: i32, offsets: [i32; 2]) -> Option<Self> {
        let find = |table: &[u8; 36], offset: i32| {
            let place = usize::try_from(quant + offset - 16).ok()?;
            Some(i32::from(table[place.min(35)]))
        };
        let changes = usize::try_from(quant + offsets[0] - 17).ok();
        Some(Self {
            step: find(&STEPS, offsets[0])?,
            side: find(&SIDES, offsets[1])?,
            changes: changes.map_or([0; 3], |place| CHANGES[place.min(34)]),
        })
    }
}

/// Smooths an edge of the light.
fn smooth_light(data: &mut [u8], edge: Edge, strengths: [u8; 4], limits: &Limits) {
    let across = edge.across;
    let mut start = edge.start;
    for strength in strengths {
        if strength == 0 {
            start += edge.length * edge.along;
            continue;
        }
        for _ in 0..edge.length {
            let at = start;
            start += edge.along;
            let get = |place: usize| i32::from(data[place]);
            let (p0, q0) = (get(at - across), get(at));
            if (p0 - q0).abs() >= limits.step {
                continue;
            }
            let (p1, q1) = (get(at - 2 * across), get(at + across));
            if (p1 - p0).abs() >= limits.side || (q1 - q0).abs() >= limits.side {
                continue;
            }
            let (p2, q2) = (get(at - 3 * across), get(at + 2 * across));
            let is_flat_before = (p2 - p0).abs() < limits.side;
            let is_flat_after = (q2 - q0).abs() < limits.side;
            if strength < 4 {
                let most = i32::from(limits.changes[usize::from(strength) - 1]);
                let middle = (p0 + q0 + 1) >> 1;
                if is_flat_before {
                    let change = ((p2 + middle - 2 * p1) >> 1).clamp(-most, most);
                    data[at - 2 * across] = (p1 + change) as u8;
                }
                if is_flat_after {
                    let change = ((q2 + middle - 2 * q1) >> 1).clamp(-most, most);
                    data[at + across] = (q1 + change) as u8;
                }
                let most = most + i32::from(is_flat_before) + i32::from(is_flat_after);
                let change = ((4 * (q0 - p0) + p1 - q1 + 4) >> 3).clamp(-most, most);
                data[at - across] = (p0 + change).clamp(0, 255) as u8;
                data[at] = (q0 - change).clamp(0, 255) as u8;
                continue;
            }
            let is_small = (p0 - q0).abs() < (limits.step >> 2) + 2;
            if is_flat_before && is_small {
                let p3 = get(at - 4 * across);
                data[at - across] = ((p2 + 2 * (p1 + p0 + q0) + q1 + 4) >> 3) as u8;
                data[at - 2 * across] = ((p2 + p1 + p0 + q0 + 2) >> 2) as u8;
                data[at - 3 * across] = ((2 * p3 + 3 * p2 + p1 + p0 + q0 + 4) >> 3) as u8;
            } else {
                data[at - across] = ((2 * p1 + p0 + q1 + 2) >> 2) as u8;
            }
            if is_flat_after && is_small {
                let q3 = i32::from(data[at + 3 * across]);
                data[at] = ((p1 + 2 * (p0 + q0 + q1) + q2 + 4) >> 3) as u8;
                data[at + across] = ((p0 + q0 + q1 + q2 + 2) >> 2) as u8;
                data[at + 2 * across] = ((2 * q3 + 3 * q2 + q1 + q0 + p0 + 4) >> 3) as u8;
            } else {
                data[at] = ((2 * q1 + q0 + p1 + 2) >> 2) as u8;
            }
        }
    }
}

/// Smooths an edge of a color, where only the pixels next to it change.
fn smooth_color(data: &mut [u8], edge: Edge, strengths: [u8; 4], limits: &Limits) {
    let across = edge.across;
    for (part, strength) in strengths.into_iter().enumerate() {
        if strength == 0 {
            continue;
        }
        for step in 0..edge.length {
            let at = edge.start + (part * edge.length + step) * edge.along;
            let get = |place: usize| i32::from(data[place]);
            let (p1, p0) = (get(at - 2 * across), get(at - across));
            let (q0, q1) = (get(at), get(at + across));
            if (p0 - q0).abs() >= limits.step
                || (p1 - p0).abs() >= limits.side
                || (q1 - q0).abs() >= limits.side
            {
                continue;
            }
            let (before, after) = if strength < 4 {
                let most = i32::from(limits.changes[usize::from(strength) - 1]) + 1;
                let change = ((4 * (q0 - p0) + p1 - q1 + 4) >> 3).clamp(-most, most);
                ((p0 + change).clamp(0, 255), (q0 - change).clamp(0, 255))
            } else {
                ((2 * p1 + p0 + q1 + 2) >> 2, (2 * q1 + q0 + p1 + 2) >> 2)
            };
            (data[at - across], data[at]) = (before as u8, after as u8);
        }
    }
}

/// Do two blocks of four pixels come from different places? They are given by their
/// places in the lists of quarters and of blocks.
fn is_apart(frame: &Frame, one: (usize, usize), two: (usize, usize)) -> bool {
    let sources = |quarter: usize| [0, 1].map(|list: usize| frame.sources[list][quarter]);
    let (from_one, from_two) = (sources(one.0), sources(two.0));
    let is_far = |first: usize, second: usize| {
        if from_one[first] == 0 {
            return false;
        }
        let (a, b) = (frame.moves[first][one.1], frame.moves[second][two.1]);
        a[0].abs_diff(b[0]) >= 4 || a[1].abs_diff(b[1]) >= 4
    };
    let is_same = from_one == from_two && !is_far(0, 0) && !is_far(1, 1);
    let is_crossed = from_one == [from_two[1], from_two[0]] && !is_far(0, 1) && !is_far(1, 0);
    !is_same && !is_crossed
}

impl Work {
    /// Smooths a row of large blocks.
    pub fn smooth(&mut self, y: usize, styles: &[Style]) {
        for x in 0..self.width {
            let index = y * self.width + x;
            let info = self.infos[index];
            let Some(&style) = styles.get(usize::from(info.slice)) else {
                continue;
            };
            if style.smoothing == 1 {
                continue;
            }
            let slice = info.slice;
            let near = |is_inside: bool, back: usize| {
                let info = is_inside.then(|| self.infos[index - back]);
                info.filter(|near| style.smoothing == 0 || near.slice == slice)
            };
            let (left, top) = (near(x > 0, 1), near(y > 0, self.width));
            self.smooth_edges(x, y, &info, left, &style, false);
            self.smooth_edges(x, y, &info, top, &style, true);
        }
    }

    /// Smooths the four edges in one direction. `before` is the block on the other side
    /// of the first one.
    fn smooth_edges(
        &mut self,
        x: usize,
        y: usize,
        info: &Info,
        before: Option<Info>,
        style: &Style,
        is_level: bool,
    ) {
        for line in 0..4 {
            let other = if line == 0 {
                match before {
                    Some(other) => other,
                    None => continue,
                }
            } else {
                *info
            };
            if line % 2 == 1 && info.is_wide {
                continue;
            }
            let strengths = self.strengths(x, y, info, &other, line, is_level);
            if strengths == [0; 4] {
                continue;
            }
            for (at, plane) in self.frame.planes.iter_mut().enumerate() {
                if at > 0 && line % 2 == 1 {
                    continue;
                }
                let quant = |quant: i8| match at {
                    0 => i32::from(quant),
                    _ => color_quant(quant.into(), style.color_quants[at - 1]),
                };
                let quant = (quant(info.quant) + quant(other.quant) + 1) >> 1;
                let Some(limits) = Limits::new(quant, style.offsets) else {
                    continue;
                };
                let (size, length) = if at == 0 { (16, 4) } else { (8, 2) };
                let (across, along) = if is_level {
                    (plane.width, 1)
                } else {
                    (1, plane.width)
                };
                let edge = Edge {
                    start: (y * plane.width + x) * size + line * length * across,
                    across,
                    along,
                    length,
                };
                if at == 0 {
                    smooth_light(&mut plane.data, edge, strengths, &limits);
                } else {
                    smooth_color(&mut plane.data, edge, strengths, &limits);
                }
            }
        }
    }

    /// How strong each of the four parts of an edge needs to be smoothed.
    fn strengths(
        &self,
        x: usize,
        y: usize,
        info: &Info,
        other: &Info,
        line: usize,
        is_level: bool,
    ) -> [u8; 4] {
        if info.is_own || other.is_own {
            return [if line == 0 { 4 } else { 3 }; 4];
        }
        if line > 0 && info.is_skipped && !info.is_direct {
            return [0; 4];
        }
        let stride = 4 * self.width;
        core::array::from_fn(|part| {
            let (left, top) = if is_level { (part, line) } else { (line, part) };
            let across = if is_level { 4 } else { 1 };
            let bit = top * 4 + left;
            let bit_before = if line == 0 {
                bit + 3 * across
            } else {
                bit - across
            };
            if info.filled >> bit & 1 != 0 || other.filled >> bit_before & 1 != 0 {
                return 2;
            }
            let (left, top) = (x * 4 + left, y * 4 + top);
            let place = |left: usize, top: usize| {
                (top / 2 * 2 * self.width + left / 2, top * stride + left)
            };
            let one = place(left, top);
            let two = if is_level {
                place(left, top - 1)
            } else {
                place(left - 1, top)
            };
            u8::from(is_apart(&self.frame, one, two))
        })
    }
}
