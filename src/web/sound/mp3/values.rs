//! The values of the lines: as they are written, and what they mean.

use super::bands::{Band, Bands};
use super::factors::Factors;
use super::side::Half;
use super::tables;
use crate::sound::bits::Bits;
use crate::sound::tree::Tree;
use crate::sound::waves::roots;
use alloc::vec::Vec;

/// A number of the sound, in parts of 2^26.
pub type Lines = [i32; 576];

/// The largest value that can be written: 15 and 13 more bits.
const LARGEST: usize = 15 + (1 << 13);

/// Everything that is needed to read values.
pub struct Reader {
    pairs: [Option<Tree>; 25],
    fours: Tree,
    /// The third root of each value, in parts of 2^24.
    roots: Vec<u32>,
}

impl Reader {
    pub fn new() -> Self {
        let mut pairs = [const { None }; 25];
        for (number, text) in tables::CODES {
            pairs[usize::from(number)] = Some(Tree::new(text, 2));
        }
        Self {
            pairs,
            fours: Tree::new(tables::FOURS, 4),
            roots: roots(LARGEST),
        }
    }

    /// Reads the values of one channel, in the order of the file. `end` is the bit after
    /// them. Returns how many there are.
    pub fn read(&self, bits: &mut Bits, half: &Half, end: usize, values: &mut Lines) -> usize {
        values.fill(0);
        let mut signed = |bits: &mut Bits, place: usize, value: usize| {
            if value != 0 {
                let value = value as i32;
                values[place] = if bits.is_set() { -value } else { value };
            }
        };
        let mut place = 0;
        while place < half.paired && bits.place < end {
            let part = half.ends.iter().filter(|&&end| place >= end).count();
            let (tree, more) = match half.tables[part] {
                number @ 0..16 => (number, 0),
                number @ 16..24 => (16, [1, 2, 3, 4, 6, 8, 10, 13][number - 16]),
                number => (24, [4, 5, 6, 7, 8, 9, 11, 13][number - 24]),
            };
            // Without a table, all of them are zero.
            if let Some(tree) = &self.pairs[tree] {
                let pair = usize::from(tree.read(bits));
                for (place, mut value) in [(place, pair >> 4), (place + 1, pair & 15)] {
                    if value == 15 {
                        value += bits.take(more);
                    }
                    signed(bits, place, value);
                }
            }
            place += 2;
        }
        // Then come groups of four that are only 0 or 1, until there are no more bits.
        while place + 4 <= 576 && bits.place < end {
            let four = if half.has_plain_fours {
                let bits = bits.take(4) ^ 15;
                core::array::from_fn(|i| bits >> (3 - i) & 1)
            } else {
                let digits = usize::from(self.fours.read(bits));
                core::array::from_fn::<_, 4, _>(|i| digits >> (12 - 4 * i) & 1)
            };
            for (i, value) in four.into_iter().enumerate() {
                signed(bits, place + i, value);
            }
            place += 4;
        }
        if bits.place > end {
            // The last ones came from bits that belong to something else.
            let last = place.saturating_sub(4);
            values[last..place].fill(0);
            place = last;
        }
        place
    }

    /// Turns values into lines, in the order of the frequencies.
    pub fn lines(
        &self,
        values: &Lines,
        half: &Half,
        has_extra: bool,
        factors: &Factors,
        bands: &Bands,
        lines: &mut Lines,
    ) {
        const EXTRA: [u8; 22] = [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 3, 2, 0,
        ];
        lines.fill(0);
        let step = if half.has_large_steps { 4 } else { 2 };
        for (band, factor) in bands.of(half).zip(factors.values) {
            let extra = band.long.filter(|_| has_extra).map_or(0, |n| EXTRA[n]);
            let quieter = if band.long.is_none() {
                half.quieter[band.part] * 8
            } else {
                0
            };
            let gain = half.gain - 210 - quieter - step * i32::from(factor + extra);
            self.scale(values, band, gain, lines);
        }
    }

    /// `gain` is in fourths of a power of two.
    fn scale(&self, values: &Lines, band: Band, gain: i32, lines: &mut Lines) {
        /// These powers in parts of 2^30.
        const FOURTHS: [u32; 4] = [1_073_741_824, 1_276_901_417, 1_518_500_250, 1_805_811_301];

        let factor = FOURTHS[(gain & 3) as usize];
        // The product has 54 bits after the point.
        let down = 28 - (gain >> 2);
        for (i, &value) in values[band.start..][..band.count].iter().enumerate() {
            if value == 0 {
                continue;
            }
            let size = value.unsigned_abs();
            // It counts as itself times its third root.
            let size = u64::from(size) * u64::from(self.roots[size as usize]);
            let size = (u128::from(size) * u128::from(factor)) >> down.min(127);
            let size = size.min(1 << 30) as i32;
            lines[band.first + i * band.step] = if value < 0 { -size } else { size };
        }
    }
}
