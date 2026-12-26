//! Guesses blocks from the pixels next to them, and adds what was different.

use crate::picture::filled;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Everything has the average of what is next to it.
    Average,
    /// It goes on in both directions.
    Slope,
    Top,
    Left,
}

/// The same for small blocks. More of them go along diagonals.
pub const AVERAGE: u8 = 0;
pub const SLOPE: u8 = 1;
pub const TOP: u8 = 2;
pub const LEFT: u8 = 3;

/// The brightness or one of the colors. It has one more row above and one more
/// column to the left, with the values that the format sets for them.
pub struct Plane {
    pub pixels: Vec<u8>,
    pub stride: usize,
}

const ABOVE: u8 = 127;
const BEFORE: u8 = 129;

/// Turns the averages of 16 blocks from coefficients into values.
pub fn spread(from: &[i32; 16]) -> [i32; 16] {
    let mut half = [0; 16];
    for i in 0..4 {
        let (a, b) = (from[i] + from[12 + i], from[4 + i] + from[8 + i]);
        let (c, d) = (from[4 + i] - from[8 + i], from[i] - from[12 + i]);
        half[i] = a + b;
        half[4 + i] = d + c;
        half[8 + i] = a - b;
        half[12 + i] = d - c;
    }
    let mut result = [0; 16];
    for (from, to) in half
        .as_chunks::<4>()
        .0
        .iter()
        .zip(result.as_chunks_mut::<4>().0)
    {
        let first = from[0] + 3;
        let (a, b) = (first + from[3], from[1] + from[2]);
        let (c, d) = (from[1] - from[2], first - from[3]);
        to[0] = (a + b) >> 3;
        to[1] = (d + c) >> 3;
        to[2] = (a - b) >> 3;
        to[3] = (d - c) >> 3;
    }
    result
}

/// One direction of the transform for a block.
fn turn(from: [i32; 4]) -> [i32; 4] {
    // The square root of two times a cosine and a sine, as parts of 65536.
    // Damaged pictures can have very large values.
    let part = |value: i32, factor: i64| ((i64::from(value) * factor) >> 16) as i32;
    let long = |value: i32| part(value, 20091) + value;
    let short = |value: i32| part(value, 35468);
    let (a, b) = (from[0] + from[2], from[0] - from[2]);
    let c = short(from[1]) - long(from[3]);
    let d = long(from[1]) + short(from[3]);
    [a + d, b + c, b - c, a - d]
}

impl Plane {
    pub fn new(width: usize, height: usize) -> Result<Self, &'static str> {
        let stride = width + 1;
        let mut pixels = filled(BEFORE, stride * (height + 1))?;
        pixels[..stride].fill(ABOVE);
        Ok(Self { pixels, stride })
    }

    /// Where a pixel is, without the row and column that are extra.
    pub fn at(&self, x: usize, y: usize) -> usize {
        (y + 1) * self.stride + x + 1
    }

    /// Guesses a whole square.
    pub fn predict(&mut self, x: usize, y: usize, size: usize, mode: Mode) {
        let start = self.at(x, y);
        let stride = self.stride;
        let above = start - stride;
        match mode {
            Mode::Average => {
                let mut sum = 0;
                let mut count = 0;
                if y > 0 {
                    let row = &self.pixels[above..above + size];
                    sum += row.iter().map(|&pixel| u32::from(pixel)).sum::<u32>();
                    count += size as u32;
                }
                if x > 0 {
                    let column = (0..size).map(|row| self.pixels[start + row * stride - 1]);
                    sum += column.map(u32::from).sum::<u32>();
                    count += size as u32;
                }
                let average = (sum + count / 2).checked_div(count).unwrap_or(128) as u8;
                for row in 0..size {
                    self.pixels[start + row * stride..][..size].fill(average);
                }
            }
            Mode::Slope => {
                let corner = i32::from(self.pixels[above - 1]);
                for row in 0..size {
                    let line = start + row * stride;
                    let change = i32::from(self.pixels[line - 1]) - corner;
                    for column in 0..size {
                        let top = i32::from(self.pixels[above + column]);
                        self.pixels[line + column] = (top + change).clamp(0, 255) as u8;
                    }
                }
            }
            Mode::Top => {
                for row in 0..size {
                    self.pixels
                        .copy_within(above..above + size, start + row * stride);
                }
            }
            Mode::Left => {
                for row in 0..size {
                    let line = start + row * stride;
                    let left = self.pixels[line - 1];
                    self.pixels[line..line + size].fill(left);
                }
            }
        }
    }

    /// The four pixels that come after the row above a square.
    pub fn above_right(&self, x: usize, y: usize) -> [u8; 4] {
        if y == 0 {
            return [ABOVE; 4];
        }
        let start = self.at(x + 16, y) - self.stride;
        if x + 17 >= self.stride {
            // There is nothing, so the last pixel goes on.
            return [self.pixels[start - 1]; 4];
        }
        core::array::from_fn(|place| self.pixels[start + place])
    }

    /// Guesses 4 by 4 pixels. `right` is what comes after the row above, if it is
    /// somewhere else.
    pub fn predict_small(&mut self, x: usize, y: usize, mode: u8, right: Option<[u8; 4]>) {
        let start = self.at(x, y);
        let stride = self.stride;
        let above = start - stride;
        // Everything next to it, from the bottom left over the corner to the
        // right: 4 to the left, the corner, 4 above, and 4 after them.
        let mut edge = [0u32; 13];
        for place in 0..4 {
            edge[3 - place] = self.pixels[start + place * stride - 1].into();
            edge[5 + place] = self.pixels[above + place].into();
            let after = match right {
                Some(right) => right[place],
                None => self.pixels[above + 4 + place],
            };
            edge[9 + place] = after.into();
        }
        edge[4] = self.pixels[above - 1].into();
        // Averages of two and three neighbors.
        let two = |at: usize| ((edge[at] + edge[at + 1] + 1) >> 1) as u8;
        let mix = |a: u32, b: u32, c: u32| ((a + 2 * b + c + 2) >> 2) as u8;
        let three = |at: usize| mix(edge[at - 1], edge[at], edge[at + 1]);
        let sum: u32 = edge[..4].iter().chain(&edge[5..9]).sum();
        let average = ((sum + 4) >> 3) as u8;
        for row in 0..4 {
            for column in 0..4 {
                let pixel = match mode {
                    AVERAGE => average,
                    SLOPE => {
                        let sum = edge[5 + column] + edge[3 - row];
                        sum.saturating_sub(edge[4]).min(255) as u8
                    }
                    TOP => three(5 + column),
                    LEFT if row == 3 => mix(edge[1], edge[0], edge[0]),
                    LEFT => three(3 - row),
                    // Down and to the right.
                    4 => three(4 + column - row),
                    // The same, but steeper.
                    5 => match (2 * column + 1).checked_sub(row) {
                        Some(along) if along % 2 == 1 => two(4 + along / 2),
                        Some(along) => three(4 + along / 2),
                        None => three(5 - row),
                    },
                    // Down and to the left.
                    6 if column + row == 6 => mix(edge[11], edge[12], edge[12]),
                    6 => three(6 + column + row),
                    // The same, but steeper. Two pixels do not follow the rule.
                    7 => match (column, row) {
                        (3, 2) => three(10),
                        (3, 3) => three(11),
                        _ if row % 2 == 0 => two(5 + column + row / 2),
                        _ => three(6 + column + row / 2),
                    },
                    // Down and to the right, but flatter.
                    8 => match (2 * row + 1).checked_sub(column) {
                        Some(along) if along % 2 == 1 => two(3 - along / 2),
                        Some(along) => three(4 - along / 2),
                        None => three(3 + column),
                    },
                    // Up and to the right.
                    _ => match column + 2 * row {
                        along @ (0 | 2 | 4) => two(2 - along / 2),
                        along @ (1 | 3) => three(2 - along / 2),
                        5 => mix(edge[1], edge[0], edge[0]),
                        _ => edge[0] as u8,
                    },
                };
                self.pixels[start + row * stride + column] = pixel;
            }
        }
    }

    /// Adds what was different from the guess to 4 by 4 pixels.
    pub fn add(&mut self, x: usize, y: usize, block: &[i32; 16]) {
        if block.iter().all(|&value| value == 0) {
            return;
        }
        let columns: [[i32; 4]; 4] =
            core::array::from_fn(|i| turn([block[i], block[4 + i], block[8 + i], block[12 + i]]));
        let start = self.at(x, y);
        for row in 0..4 {
            let line = [
                columns[0][row] + 4,
                columns[1][row],
                columns[2][row],
                columns[3][row],
            ];
            let to = &mut self.pixels[start + row * self.stride..][..4];
            for (pixel, change) in to.iter_mut().zip(turn(line)) {
                *pixel = (i32::from(*pixel) + (change >> 3)).clamp(0, 255) as u8;
            }
        }
    }
}
