//! Turns the lines of a half into 32 bands of 18 moments each.

use super::side::{Half, Shape};
use super::values::Lines;
use crate::sound::waves::{ONE, cosine, sine};
use alloc::boxed::Box;

/// For each moment, all bands.
pub type Moments = [[i32; 32]; 18];

pub struct Turner {
    /// How much each of 18 lines adds to 36 moments.
    long: Box<[[i32; 18]; 36]>,
    /// The same for the short ones, with 6 lines and 12 moments.
    short: [[i32; 6]; 12],
    /// How loud the 36 moments are, for each shape.
    fades: [[i32; 36]; 4],
}

/// Bands start before the last ones have ended. This is what is left of them.
pub type Rest = [[i32; 18]; 32];

impl Turner {
    pub fn new() -> Self {
        fn turns<const LINES: usize, const MOMENTS: usize>() -> [[i32; LINES]; MOMENTS] {
            let count = MOMENTS as i64;
            core::array::from_fn(|moment| {
                core::array::from_fn(|line| {
                    let part = (2 * moment as i64 + 1 + count / 2) * (2 * line as i64 + 1);
                    cosine(part, 4 * count) as i32
                })
            })
        }
        let long = |i: usize| sine(2 * i as i64 + 1, 144);
        let short = |i: usize| sine(2 * i as i64 + 1, 48);
        let start = |i: usize| match i {
            0..18 => long(i),
            18..24 => ONE,
            24..30 => short(i - 18),
            _ => 0,
        };
        let fade = |shape: Shape, i: usize| match shape {
            Shape::Long => long(i),
            Shape::Start => start(i),
            Shape::Short if i < 12 => short(i),
            Shape::Short => 0,
            Shape::Stop => start(35 - i),
        };
        let shapes = [Shape::Long, Shape::Start, Shape::Short, Shape::Stop];
        Self {
            long: Box::new(turns()),
            short: turns(),
            fades: shapes.map(|shape| core::array::from_fn(|i| fade(shape, i) as i32)),
        }
    }

    /// `rest` is that of the same channel, and changes.
    pub fn turn(&self, lines: &mut Lines, half: &Half, rest: &mut Rest) -> Box<Moments> {
        mix_neighbors(lines, half);
        let mut moments = Box::new([[0; 32]; 18]);
        let (all, _) = lines.as_chunks::<18>();
        for (band, (lines, rest)) in all.iter().zip(rest).enumerate() {
            let shape = if half.is_mixed && band < 2 {
                Shape::Long
            } else {
                half.shape
            };
            let mut waves = [0; 36];
            // Most of the high bands are empty.
            if lines.iter().any(|&line| line != 0) {
                if shape == Shape::Short {
                    self.short(lines, &mut waves);
                } else {
                    self.long(lines, shape, &mut waves);
                }
            }
            for (moment, bands) in moments.iter_mut().enumerate() {
                let value = waves[moment].saturating_add(rest[moment]);
                // Every second band is upside down.
                let is_turned = band & moment & 1 != 0;
                bands[band] = if is_turned { -value } else { value };
                rest[moment] = waves[moment + 18];
            }
        }
        moments
    }

    fn long(&self, lines: &[i32; 18], shape: Shape, waves: &mut [i32; 36]) {
        let fades = &self.fades[shape as usize];
        for ((wave, turns), fade) in waves.iter_mut().zip(&*self.long).zip(fades) {
            *wave = times(sum(lines.iter(), turns), *fade);
        }
    }

    /// Three after each other, which overlap.
    fn short(&self, lines: &[i32; 18], waves: &mut [i32; 36]) {
        let fades = &self.fades[Shape::Short as usize];
        for part in 0..3 {
            for (i, (turns, fade)) in self.short.iter().zip(fades).enumerate() {
                let lines = lines[part..].iter().step_by(3);
                let value = times(sum(lines, turns), *fade);
                let wave = &mut waves[6 + part * 6 + i];
                *wave = wave.saturating_add(value);
            }
        }
    }
}

fn times(value: i32, factor: i32) -> i32 {
    ((i64::from(value) * i64::from(factor) + (1 << 29)) >> 30) as i32
}

fn sum<'a>(lines: impl Iterator<Item = &'a i32>, turns: &[i32]) -> i32 {
    let parts = lines.zip(turns);
    let parts = parts.map(|(&line, &turn)| (i64::from(line) * i64::from(turn)) >> 4);
    let sum: i64 = parts.sum();
    (sum >> 26).clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// The filter that made the bands lets some of each one through to the next. This
/// takes that away again.
fn mix_neighbors(lines: &mut Lines, half: &Half) {
    /// How much stays, and how much comes from the other side.
    const STAYS: [i32; 8] = [
        920_726_018,
        946_763_260,
        1_019_655_998,
        1_055_826_004,
        1_068_929_116,
        1_072_840_480,
        1_073_633_586,
        1_073_734_474,
    ];
    const COMES: [i32; 8] = [
        -552_435_611,
        -506_518_344,
        -336_486_479,
        -195_327_811,
        -101_548_266,
        -43_986_460,
        -15_245_597,
        -3_972_818,
    ];
    let count = match (half.shape, half.is_mixed) {
        (Shape::Short, false) => 0,
        (Shape::Short, true) => 1,
        _ => 31,
    };
    for middle in (1..=count).map(|band| band * 18) {
        for (i, (stays, comes)) in STAYS.into_iter().zip(COMES).enumerate() {
            let (low, high) = (lines[middle - 1 - i], lines[middle + i]);
            lines[middle - 1 - i] = times(low, stays).saturating_sub(times(high, comes));
            lines[middle + i] = times(high, stays).saturating_add(times(low, comes));
        }
    }
}
