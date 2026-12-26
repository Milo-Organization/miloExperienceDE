//! The lines of a half belong to bands, and each band has a factor.

use super::side::{Half, Shape};

/// Where the bands start, and where the last one ends.
pub struct Bands {
    pub long: [usize; 23],
    /// For one of the three short parts.
    pub short: [usize; 14],
}

/// How many lines each band has. The rates are in the order of the headers: those of
/// MPEG-1, of MPEG-2, and of 2.5.
#[rustfmt::skip]
const LONG: [[u8; 22]; 9] = [
    [4, 4, 4, 4, 4, 4, 6, 6, 8, 8, 10, 12, 16, 20, 24, 28, 34, 42, 50, 54, 76, 158],
    [4, 4, 4, 4, 4, 4, 6, 6, 6, 8, 10, 12, 16, 18, 22, 28, 34, 40, 46, 54, 54, 192],
    [4, 4, 4, 4, 4, 4, 6, 6, 8, 10, 12, 16, 20, 24, 30, 38, 46, 56, 68, 84, 102, 26],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 18, 22, 26, 32, 38, 46, 54, 62, 70, 76, 36],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [12, 12, 12, 12, 12, 12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 76, 90, 2, 2, 2, 2, 2],
];
#[rustfmt::skip]
const SHORT: [[u8; 13]; 9] = [
    [4, 4, 4, 4, 6, 8, 10, 12, 14, 18, 22, 30, 56],
    [4, 4, 4, 4, 6, 6, 10, 12, 14, 16, 20, 26, 66],
    [4, 4, 4, 4, 6, 8, 12, 16, 20, 26, 34, 42, 12],
    [4, 4, 4, 6, 6, 8, 10, 14, 18, 26, 32, 42, 18],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 32, 44, 12],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 30, 40, 18],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 30, 40, 18],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 30, 40, 18],
    [8, 8, 8, 12, 16, 20, 24, 28, 36, 2, 2, 2, 26],
];

/// The most bands that a half can have.
pub const MOST: usize = 39;

/// A band of a half.
#[derive(Clone, Copy)]
pub struct Band {
    /// Its first line in the order of the file.
    pub start: usize,
    pub count: usize,
    /// Its first line in the order of the frequencies.
    pub first: usize,
    /// How far apart its lines are there.
    pub step: usize,
    /// Which of the three short parts it is for, or 0.
    pub part: usize,
    /// Long bands have a number that some of them get something extra for.
    pub long: Option<usize>,
}

impl Bands {
    pub fn new(number: usize) -> Self {
        fn starts<const N: usize>(counts: &[u8]) -> [usize; N] {
            let mut sum = 0;
            let mut counts = counts.iter();
            core::array::from_fn(|_| {
                let start = sum;
                sum += usize::from(counts.next().copied().unwrap_or(0));
                start
            })
        }
        Self {
            long: starts(&LONG[number]),
            short: starts(&SHORT[number]),
        }
    }

    /// Goes through the bands in the order of the file, with the number that each has
    /// there.
    pub fn of(&self, half: &Half) -> impl DoubleEndedIterator<Item = Band> + '_ {
        let (long, short) = match (half.shape, half.is_mixed) {
            (Shape::Short, false) => (0, 0),
            // The lowest 36 lines.
            (Shape::Short, true) => (self.long.iter().position(|&s| s >= 36).unwrap_or(8), 3),
            _ => (22, 13),
        };
        let long = (0..long).map(|number| Band {
            start: self.long[number],
            count: self.long[number + 1] - self.long[number],
            first: self.long[number],
            step: 1,
            part: 0,
            long: Some(number),
        });
        let short = (short * 3..39).map(|number| {
            let (number, part) = (number / 3, number % 3);
            let first = self.short[number] * 3;
            let count = self.short[number + 1] - self.short[number];
            Band {
                start: first + part * count,
                count,
                first: first + part,
                step: 3,
                part,
                long: None,
            }
        });
        long.chain(short)
    }
}
