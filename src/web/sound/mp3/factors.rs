//! The factors, which say how loud each band is.

use super::bands::MOST;
use super::side::{Half, Shape};
use crate::sound::bits::Bits;

/// The factors of one channel, in the order of its bands.
#[derive(Clone, Copy)]
pub struct Factors {
    pub values: [u8; MOST],
    /// If the factors are directions, these are none.
    pub is_none: [bool; MOST],
}

impl Default for Factors {
    fn default() -> Self {
        Self {
            values: [0; MOST],
            is_none: [false; MOST],
        }
    }
}

impl Factors {
    /// Reads those of MPEG-1. `before` has those of the first half, and `shares` says
    /// which of them count for the second half too.
    pub fn read(bits: &mut Bits, half: &Half, shares: usize, before: &Self) -> Self {
        const FIRST: [usize; 16] = [0, 0, 0, 0, 3, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4];
        const SECOND: [usize; 16] = [0, 1, 2, 3, 0, 1, 2, 3, 1, 2, 3, 1, 2, 3, 2, 3];
        /// Where the groups end that can be the same in both halves.
        const GROUPS: [usize; 4] = [6, 11, 16, 21];

        let is_short = half.shape == Shape::Short;
        let (change, end) = match (is_short, half.is_mixed) {
            (false, _) => (11, 21),
            (true, false) => (18, 36),
            (true, true) => (17, 35),
        };
        let sizes = [FIRST[half.storage], SECOND[half.storage]];
        let mut factors = Self::default();
        for number in 0..end {
            let group = GROUPS.iter().position(|&end| number < end).unwrap_or(3);
            factors.values[number] = if !is_short && shares >> (3 - group) & 1 != 0 {
                before.values[number]
            } else {
                bits.take(sizes[usize::from(number >= change)]) as u8
            };
        }
        factors.is_none = factors.values.map(|value| value >= 7);
        factors
    }

    /// Reads those of the later versions. Also says whether high bands get extra.
    pub fn read_later(bits: &mut Bits, half: &Half, is_direction: bool) -> (Self, bool) {
        /// How many factors have each of the four sizes: for long, short and mixed.
        const COUNTS: [[[usize; 4]; 3]; 6] = [
            [[6, 5, 5, 5], [9, 9, 9, 9], [6, 9, 9, 9]],
            [[6, 5, 7, 3], [9, 9, 12, 6], [6, 9, 12, 6]],
            [[11, 10, 0, 0], [18, 18, 0, 0], [15, 18, 0, 0]],
            [[7, 7, 7, 0], [12, 12, 12, 0], [6, 15, 12, 0]],
            [[6, 6, 6, 3], [12, 9, 9, 6], [6, 12, 9, 6]],
            [[8, 8, 5, 0], [15, 12, 9, 0], [6, 18, 9, 0]],
        ];

        let storage = half.storage;
        let (row, sizes) = if is_direction {
            match storage / 2 {
                n @ 0..180 => (3, [n / 36, n % 36 / 6, n % 6, 0]),
                n @ 180..244 => (4, [(n - 180) / 16, (n - 180) / 4 % 4, n % 4, 0]),
                n => (5, [(n - 244) / 3, (n - 244) % 3, 0, 0]),
            }
        } else {
            match storage {
                n @ 0..400 => (0, [n / 80, n / 16 % 5, n / 4 % 4, n % 4]),
                n @ 400..500 => (1, [(n - 400) / 20, (n - 400) / 4 % 5, n % 4, 0]),
                n => (2, [(n - 500) / 3, (n - 500) % 3, 0, 0]),
            }
        };
        let column = match (half.shape, half.is_mixed) {
            (Shape::Short, true) => 2,
            (Shape::Short, false) => 1,
            _ => 0,
        };
        let mut factors = Self::default();
        let mut number = 0;
        for (count, size) in COUNTS[row][column].into_iter().zip(sizes) {
            for _ in 0..count {
                let value = bits.take(size);
                factors.values[number] = value as u8;
                factors.is_none[number] = size > 0 && value + 1 == 1 << size;
                number += 1;
            }
        }
        (factors, row == 2)
    }
}
