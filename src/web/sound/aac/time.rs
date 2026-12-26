//! Turns lines into samples.

use super::lines::{LINES, Lines};
use super::side::{Frame, Kind};
use crate::sound::waves::{ONE, cosine, sine};
use alloc::vec;
use alloc::vec::Vec;

/// Samples are in parts of two to the power of this.
pub const MORE_BITS: u32 = 4;
const SHORT: usize = LINES / 8;

/// What a channel has left from the last frame.
pub struct Rest {
    samples: Vec<i32>,
    is_narrow: bool,
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            samples: vec![0; LINES],
            is_narrow: false,
        }
    }
}

/// A number with two parts, which can be turned.
type Pair = [i32; 2];

fn turned(value: Pair, by: Pair) -> Pair {
    let [a, b, c, d] = [value[0], value[1], by[0], by[1]].map(i64::from);
    let round = |sum: i64| ((sum + (1 << 29)) >> 30) as i32;
    [round(a * c - b * d), round(a * d + b * c)]
}

/// Turns so many lines into twice as many samples.
struct Size {
    /// How far to turn each pair of lines at the start and at the end.
    ends: Vec<Pair>,
    /// The same in between.
    steps: Vec<Pair>,
}

impl Size {
    fn new(lines: usize) -> Self {
        let turn = |part: usize, whole: usize| {
            let (part, whole) = (part as i64, whole as i64);
            [cosine(part, whole) as i32, -sine(part, whole) as i32]
        };
        let half = lines / 2;
        Self {
            ends: (0..half).map(|n| turn(8 * n + 1, 16 * lines)).collect(),
            steps: (0..half / 2).map(|n| turn(n, half)).collect(),
        }
    }

    /// The samples in the middle say everything: those before and after are the same, but
    /// in another order. This returns only these.
    fn turn(&self, lines: &[i32]) -> Vec<i32> {
        let (count, half) = (lines.len(), lines.len() / 2);
        let mut pairs: Vec<Pair> = (0..half)
            .map(|n| turned([lines[2 * n], lines[count - 1 - 2 * n]], self.ends[n]))
            .collect();
        // Sorts them by their numbers with the bits backwards.
        let shift = usize::BITS - half.trailing_zeros();
        for n in 0..half {
            let other = n.reverse_bits() >> shift;
            if n < other {
                pairs.swap(n, other);
            }
        }
        // Joins two at a time, then four, and so on. Halves keep them small enough.
        let mut size = 1;
        while size < half {
            let step = half / 2 / size;
            for pairs in pairs.chunks_exact_mut(2 * size) {
                let (low, high) = pairs.split_at_mut(size);
                for (n, (low, high)) in low.iter_mut().zip(high).enumerate() {
                    let (one, two) = (*low, turned(*high, self.steps[n * step]));
                    let halve = |sum: i64| (sum >> 1) as i32;
                    for part in 0..2 {
                        let (one, two) = (i64::from(one[part]), i64::from(two[part]));
                        low[part] = halve(one + two);
                        high[part] = halve(one - two);
                    }
                }
            }
            size *= 2;
        }
        let mut samples = vec![0; count];
        for (n, &pair) in pairs.iter().enumerate() {
            let [one, two] = turned(pair, self.ends[n]);
            samples[2 * n] = one;
            samples[count - 1 - 2 * n] = -two;
        }
        samples
    }
}

pub struct Turner {
    long: Size,
    short: Size,
    /// How samples get louder at the start, for both windows. The end is the same backwards.
    long_fades: [Vec<i32>; 2],
    short_fades: [Vec<i32>; 2],
}

/// A window that is made of the function of Bessel.
fn narrow(count: usize, shape: u64) -> Vec<i32> {
    /// The square of pi, in parts of 2^32.
    const SQUARE: u128 = 42_389_628_128;
    let count = count as u128;
    let values = (0..=count).map(|n| {
        let part = SQUARE * u128::from(shape * shape) * n * (count - n) / (count * count);
        let (mut sum, mut next) = (0u128, 1 << 32);
        for k in 1.. {
            if next == 0 {
                break;
            }
            sum += next;
            next = ((next * part) >> 32) / (k * k);
        }
        sum >> 8
    });
    let values: Vec<u128> = values.collect();
    let all: u128 = values.iter().sum();
    let mut sum = 0;
    let fades = values[..count as usize].iter().map(|value| {
        sum += value;
        ((sum << 60) / all).isqrt() as i32
    });
    fades.collect()
}

fn times(value: i32, factor: i32) -> i32 {
    ((i64::from(value) * i64::from(factor) + (1 << 29)) >> 30) as i32
}

impl Turner {
    pub fn new() -> Self {
        let round = |count: usize| {
            let fades = (0..count).map(|n| sine(2 * n as i64 + 1, 8 * count as i64) as i32);
            fades.collect::<Vec<_>>()
        };
        Self {
            long: Size::new(LINES),
            short: Size::new(SHORT),
            long_fades: [round(LINES), narrow(LINES, 4)],
            short_fades: [round(SHORT), narrow(SHORT, 6)],
        }
    }

    /// `rest` is that of the same channel, and changes.
    pub fn turn(&self, frame: &Frame, lines: &Lines, rest: &mut Rest) -> Vec<i32> {
        const ALL: i32 = ONE as i32;
        /// Where the short ones start and end in the middle of a long one.
        const EDGE: usize = (LINES - SHORT) / 2;

        let (before, now) = (usize::from(rest.is_narrow), usize::from(frame.is_narrow));
        rest.is_narrow = frame.is_narrow;
        let mut samples = core::mem::replace(&mut rest.samples, vec![0; LINES]);
        let next = &mut rest.samples;

        if frame.kind == Kind::Short {
            let mut all = vec![0i32; 2 * LINES];
            for (n, lines) in lines.as_chunks::<SHORT>().0.iter().enumerate() {
                let start = if n == 0 { before } else { now };
                let middle = self.short.turn(lines);
                let (starts, ends) = (&self.short_fades[start], &self.short_fades[now]);
                let all = &mut all[EDGE + n * SHORT..][..2 * SHORT];
                for (i, sample) in all.iter_mut().enumerate() {
                    let fade = if i < SHORT {
                        starts[i]
                    } else {
                        ends[2 * SHORT - 1 - i]
                    };
                    *sample = sample.saturating_add(times(unfold(&middle, i), fade));
                }
            }
            for (sample, new) in samples.iter_mut().zip(&all) {
                *sample = sample.saturating_add(*new);
            }
            next.copy_from_slice(&all[LINES..]);
            return samples;
        }

        let fade = |is_short: bool, window: usize, i: usize| match i.checked_sub(EDGE) {
            _ if !is_short => self.long_fades[window][i],
            None => 0,
            Some(i) => self.short_fades[window].get(i).copied().unwrap_or(ALL),
        };
        let middle = self.long.turn(&lines[..]);
        for (i, sample) in samples.iter_mut().enumerate() {
            let fade = fade(frame.kind == Kind::Stop, before, i);
            *sample = sample.saturating_add(times(unfold(&middle, i), fade));
        }
        for (i, sample) in next.iter_mut().enumerate() {
            let fade = fade(frame.kind == Kind::Start, now, LINES - 1 - i);
            *sample = times(unfold(&middle, LINES + i), fade);
        }
        samples
    }
}

/// One of all samples, from those in the middle.
fn unfold(middle: &[i32], at: usize) -> i32 {
    let count = middle.len();
    let place = at + count / 2;
    if place < count {
        middle[place]
    } else if place < 2 * count {
        middle[2 * count - 1 - place].saturating_neg()
    } else {
        middle[place - 2 * count].saturating_neg()
    }
}
