//! Guesses blocks from the pixels around them.

/// The pixels around a block of `SIZE`: those at the left from the bottom up, then the
/// corner, and then those above and further to the right.
pub struct Edge<const SIZE: usize> {
    pixels: [u8; 25],
    has_left: bool,
    has_top: bool,
}

/// What is there around a block.
#[derive(Clone, Copy, Default)]
pub struct Near {
    pub left: bool,
    pub top: bool,
    pub corner: bool,
    pub right: bool,
}

/// The average of three pixels, where the middle one counts twice.
fn three(one: u8, two: u8, three: u8) -> u8 {
    ((u32::from(one) + 2 * u32::from(two) + u32::from(three) + 2) >> 2) as u8
}

fn two(one: u8, two: u8) -> u8 {
    one.midpoint(two) + ((one ^ two) & 1)
}

impl<const SIZE: usize> Edge<SIZE> {
    /// `at` is where the block starts.
    pub fn new(pixels: &[u8], stride: usize, at: usize, near: Near) -> Self {
        let mut edge = [128; 25];
        if near.left {
            for y in 0..SIZE {
                edge[SIZE - 1 - y] = pixels[at + y * stride - 1];
            }
        }
        if near.corner {
            edge[SIZE] = pixels[at - stride - 1];
        }
        if near.top {
            let above = at - stride;
            let count = if near.right { 2 * SIZE } else { SIZE };
            edge[SIZE + 1..][..count].copy_from_slice(&pixels[above..above + count]);
            if !near.right {
                let last = pixels[above + SIZE - 1];
                edge[2 * SIZE + 1..=3 * SIZE].fill(last);
            }
        }
        Self {
            pixels: edge,
            has_left: near.left,
            has_top: near.top,
        }
    }

    /// Makes the edge softer, which is for blocks of 8.
    pub fn soften(&mut self, near: Near) {
        let old = self.pixels;
        let (corner, last) = (SIZE, 3 * SIZE);
        if near.left {
            self.pixels[0] = three(old[1], old[0], old[0]);
            for at in 1..SIZE - 1 {
                self.pixels[at] = three(old[at - 1], old[at], old[at + 1]);
            }
            let above = if near.corner {
                old[corner]
            } else {
                old[SIZE - 1]
            };
            self.pixels[SIZE - 1] = three(old[SIZE - 2], old[SIZE - 1], above);
        }
        if near.top {
            let before = if near.corner {
                old[corner]
            } else {
                old[corner + 1]
            };
            self.pixels[corner + 1] = three(before, old[corner + 1], old[corner + 2]);
            for at in corner + 2..last {
                self.pixels[at] = three(old[at - 1], old[at], old[at + 1]);
            }
            self.pixels[last] = three(old[last - 1], old[last], old[last]);
        }
        if near.corner {
            let left = if near.left {
                old[corner - 1]
            } else {
                old[corner]
            };
            let top = if near.top {
                old[corner + 1]
            } else {
                old[corner]
            };
            self.pixels[corner] = three(left, old[corner], top);
        }
    }

    /// Fills a block. `mode` is one of the nine directions of the standard.
    pub fn guess(&self, mode: u8, pixels: &mut [u8], stride: usize) {
        let edge = &self.pixels;
        let left = |at: usize| edge[SIZE - 1 - at];
        let top = |at: usize| edge[SIZE + 1 + at];
        // The average of three around a place of the edge, or of two from there on.
        let around = |at: usize| three(edge[at - 1], edge[at], edge[at + 1]);
        let pair = |at: usize| two(edge[at], edge[at + 1]);
        let mut fill = |color: &dyn Fn(usize, usize) -> u8| {
            for (y, row) in pixels.chunks_mut(stride).take(SIZE).enumerate() {
                for (x, pixel) in row[..SIZE].iter_mut().enumerate() {
                    *pixel = color(x, y);
                }
            }
        };
        match mode {
            0 => fill(&|x, _| top(x)),
            1 => fill(&|_, y| left(y)),
            3 => fill(&|x, y| {
                let next = top((x + y + 2).min(2 * SIZE - 1));
                three(top(x + y), top(x + y + 1), next)
            }),
            4 => fill(&|x, y| around(SIZE + x - y)),
            5 => fill(&|x, y| {
                if 2 * x + 1 < y {
                    around(SIZE + 1 + 2 * x - y)
                } else if y % 2 == 0 {
                    pair(SIZE + x - y / 2)
                } else {
                    around(SIZE + x - y / 2)
                }
            }),
            6 => fill(&|x, y| {
                if 2 * y + 1 < x {
                    around(SIZE - 1 + x - 2 * y)
                } else if x % 2 == 0 {
                    pair(SIZE - 1 + x / 2 - y)
                } else {
                    around(SIZE + x / 2 - y)
                }
            }),
            7 => fill(&|x, y| {
                let at = SIZE + 1 + x + y / 2;
                if y % 2 == 0 { pair(at) } else { around(at + 1) }
            }),
            8 => fill(&|x, y| {
                let at = y + x / 2;
                let last = SIZE - 1;
                match x % 2 {
                    _ if at >= last => left(last),
                    0 => two(left(at), left(at + 1)),
                    _ => three(left(at), left(at + 1), left((at + 2).min(last))),
                }
            }),
            _ => {
                let sum = |from: usize| -> u32 {
                    edge[from..from + SIZE].iter().map(|&p| u32::from(p)).sum()
                };
                let size = SIZE as u32;
                let average = match (self.has_left, self.has_top) {
                    (true, true) => (sum(0) + sum(SIZE + 1) + size) / (2 * size),
                    (true, false) => (sum(0) + size / 2) / size,
                    (false, true) => (sum(SIZE + 1) + size / 2) / size,
                    (false, false) => 128,
                };
                for row in pixels.chunks_mut(stride).take(SIZE) {
                    row[..SIZE].fill(average as u8);
                }
            }
        }
    }
}

/// Fills a block of 16, or one of 8 for a color, as a plane that goes through the edge.
fn plane(pixels: &mut [u8], stride: usize, at: usize, size: usize) {
    let half = size / 2;
    let pixel = |at: usize| i32::from(pixels[at]);
    let above = at - stride;
    let (mut across, mut down) = (0, 0);
    for step in 0..half {
        let weight = step as i32 + 1;
        across += weight * (pixel(above + half + step) - pixel(above + half - 2 - step));
        let (low, high) = (at + (half + step) * stride - 1, at + half * stride - 1);
        down += weight * (pixel(low) - pixel(high - (2 + step) * stride));
    }
    let start = 16 * (pixel(at + (size - 1) * stride - 1) + pixel(above + size - 1));
    let factor = if size == 16 { 5 } else { 34 };
    let (across, down) = ((factor * across + 32) >> 6, (factor * down + 32) >> 6);
    let middle = half as i32 - 1;
    for y in 0..size {
        let mut value = start + 16 - across * middle + down * (y as i32 - middle);
        for pixel in &mut pixels[at + y * stride..][..size] {
            *pixel = (value >> 5).clamp(0, 255) as u8;
            value += across;
        }
    }
}

/// Fills a block that starts at `at`: 0 goes down, 1 goes to the right, 2 is the average,
/// and 3 is a plane.
pub fn large(mode: u8, pixels: &mut [u8], stride: usize, at: usize, size: usize, near: Near) {
    match mode {
        0 => {
            for y in 0..size {
                pixels.copy_within(at - stride..at - stride + size, at + y * stride);
            }
        }
        1 => {
            for y in 0..size {
                let row = at + y * stride;
                let left = pixels[row - 1];
                pixels[row..row + size].fill(left);
            }
        }
        2 if size == 16 => average(pixels, stride, at, 16, near.left, near.top),
        2 => {
            // Each quarter has its own, from what is right next to it.
            let (left, top) = (near.left, near.top);
            average(pixels, stride, at, 4, left, top);
            average(pixels, stride, at + 4, 4, left && !top, top);
            average(pixels, stride, at + 4 * stride, 4, left, top && !left);
            average(pixels, stride, at + 4 * stride + 4, 4, left, top);
        }
        _ => plane(pixels, stride, at, size),
    }
}

/// `at` can be in the middle of a block of 8, and then the edge is further away.
fn average(pixels: &mut [u8], stride: usize, at: usize, size: usize, left: bool, top: bool) {
    let (mut sum, mut count) = (0, 0);
    // Where the block of 8 starts.
    let (x, y) = (at % stride, at / stride);
    let (first_x, first_y) = if size == 16 { (x, y) } else { (x & !7, y & !7) };
    if top {
        let above = (first_y - 1) * stride + x;
        sum += pixels[above..above + size]
            .iter()
            .map(|&p| u32::from(p))
            .sum::<u32>();
        count += size as u32;
    }
    if left {
        let column = (0..size).map(|row| (y + row) * stride + first_x - 1);
        sum += column.map(|at| u32::from(pixels[at])).sum::<u32>();
        count += size as u32;
    }
    let color = (sum + count / 2).checked_div(count).unwrap_or(128);
    for row in 0..size {
        pixels[at + row * stride..][..size].fill(color as u8);
    }
}
