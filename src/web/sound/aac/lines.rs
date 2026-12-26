//! Reads the lines of a channel.

use super::side::{Side, Use};
use super::tables::{BOOKS, LOUDER};
use crate::sound::bits::Bits;
use crate::sound::tree::Tree;
use crate::sound::waves::roots;
use alloc::boxed::Box;
use alloc::vec::Vec;

pub const LINES: usize = 1024;
/// How much there is of each frequency, in parts of 2^3. Short ones are after each other.
pub type Lines = Box<[i32; LINES]>;
/// More than this does not fit into what comes next.
const MOST: i32 = 1 << 30;

/// The largest number that can be written.
const LARGEST: usize = 8191;

/// Fourths of a power of two, in parts of 2^30.
const FOURTHS: [u32; 4] = [1_073_741_824, 1_276_901_417, 1_518_500_250, 1_805_811_301];

/// How groups of numbers are written: how many, how many different ones, and whether they
/// can be less than zero. If not, bits for that come after them.
const SHAPES: [(usize, usize, bool); 11] = [
    (4, 3, true),
    (4, 3, true),
    (4, 3, false),
    (4, 3, false),
    (2, 9, true),
    (2, 9, true),
    (2, 8, false),
    (2, 8, false),
    (2, 13, false),
    (2, 13, false),
    (2, 17, false),
];

pub struct Reader {
    books: Vec<Tree>,
    /// The third root of each number, in parts of 2^24.
    roots: Vec<u32>,
    /// The last number that is as good as random.
    chance: u32,
}

/// How much louder a band is than the last one.
pub fn louder(bits: &mut Bits) -> i32 {
    // This one is short enough to go through its text.
    let mut rest = LOUDER;
    while let Some(tree) = rest.strip_prefix('-') {
        rest = tree;
        if bits.bit() == 1 {
            // Skips what a zero would lead to.
            let mut open = 1;
            while open > 0 {
                let is_end = !rest.starts_with('-');
                (open, rest) = if is_end {
                    (open - 1, &rest[2..])
                } else {
                    (open + 1, &rest[1..])
                };
            }
        }
    }
    let number = rest.get(..2).map(|digits| i32::from_str_radix(digits, 16));
    number.and_then(Result::ok).unwrap_or(60) - 60
}

/// Multiplies with a power of two that is given in fourths. `down` is how far it goes back
/// after that.
pub fn scale(size: u64, fourths: i32, down: i32) -> i32 {
    let factor = FOURTHS[(fourths & 3) as usize];
    let value = u128::from(size) * u128::from(factor);
    let down = (30 + down - (fourths >> 2)).max(0);
    (value >> down.min(127)).min(MOST as u128) as i32
}

impl Reader {
    pub fn new() -> Self {
        let digits = |book: usize| if book == 10 { 3 } else { 2 };
        let books = BOOKS.iter().enumerate();
        Self {
            books: books
                .map(|(book, text)| Tree::new(text, digits(book)))
                .collect(),
            roots: roots(LARGEST),
            chance: 0x1F2E_3D4C,
        }
    }

    pub fn read(&mut self, bits: &mut Bits, side: &Side) -> Result<Lines, &'static str> {
        let mut lines = Box::new([0; LINES]);
        for (band, start, end) in side.frame.parts() {
            if let Use::Book(book) = side.uses[band] {
                self.read_band(bits, usize::from(book) - 1, &mut lines[start..end])?;
            }
        }
        if bits.is_over() {
            return Err("a frame is damaged");
        }
        for &(place, more) in &side.pulses {
            let line = &mut lines[place];
            *line = if *line > 0 {
                *line + more
            } else {
                *line - more
            };
        }
        for (band, start, end) in side.frame.parts() {
            let (lines, factor) = (&mut lines[start..end], side.factors[band]);
            match side.uses[band] {
                Use::Book(_) => {
                    for line in lines.iter_mut().filter(|line| **line != 0) {
                        // It counts as itself times its third root.
                        let size = line.unsigned_abs().min(LARGEST as u32);
                        let size = u64::from(size) * u64::from(self.roots[size as usize]);
                        *line = scale(size, factor - 100, 21) * line.signum();
                    }
                }
                Use::Noise => self.noise(lines, factor),
                _ => {}
            }
        }
        Ok(lines)
    }

    fn read_band(
        &self,
        bits: &mut Bits,
        book: usize,
        lines: &mut [i32],
    ) -> Result<(), &'static str> {
        let (count, different, is_signed) = SHAPES[book];
        for lines in lines.chunks_exact_mut(count) {
            let mut number = usize::from(self.books[book].read(bits));
            for line in lines.iter_mut().rev() {
                *line = (number % different) as i32;
                number /= different;
            }
            if is_signed {
                let half = different as i32 / 2;
                lines.iter_mut().for_each(|line| *line -= half);
                continue;
            }
            let mut turned = [false; 4];
            for (line, is_turned) in lines.iter().zip(&mut turned) {
                *is_turned = *line != 0 && bits.is_set();
            }
            for (line, is_turned) in lines.iter_mut().zip(turned) {
                if book == 10 && *line == 16 {
                    let mut size = 4;
                    while bits.is_set() {
                        size += 1;
                        if size > 12 {
                            return Err("a frame is damaged");
                        }
                    }
                    *line = (1 << size) + bits.take(size) as i32;
                }
                if is_turned {
                    *line = -*line;
                }
            }
        }
        Ok(())
    }

    /// Fills a band with noise that is as loud as wanted.
    fn noise(&mut self, lines: &mut [i32], factor: i32) {
        let mut energy = 0;
        for line in lines.iter_mut() {
            self.chance = self
                .chance
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            *line = self.chance as i32 >> 8;
            energy += i64::from(*line).pow(2) as u64;
        }
        let root = energy.isqrt().max(1);
        for line in lines {
            let part = (u64::from(line.unsigned_abs()) << 30) / root;
            *line = scale(part, factor, 27) * line.signum();
        }
    }
}
