//! Filters that hide noise. The noise gets louder where the sound is, and less elsewhere.

use super::lines::{LINES, Lines};
use super::setup::Setup;
use super::side::{Filter, Kind, Side};
use super::tables::SHAPED;

/// The factors are in parts of 2^24.
const BITS: u32 = 24;
/// More factors than this are not allowed.
const MOST: usize = 20;

pub fn shape(side: &Side, setup: &Setup, lines: &mut Lines) {
    let frame = &side.frame;
    let (long, short) = SHAPED[setup.kind];
    let most = if frame.kind == Kind::Short {
        short
    } else {
        long
    };
    let most = most.min(frame.count);
    let size = if frame.kind == Kind::Short {
        LINES / 8
    } else {
        LINES
    };
    for (filters, lines) in side.filters.iter().zip(lines.chunks_exact_mut(size)) {
        // They start with the highest frequencies.
        let mut top = frame.bands.len() - 1;
        for filter in filters {
            let bottom = top.saturating_sub(filter.length);
            let place = |band: usize| usize::from(frame.bands[band.min(most)]);
            run(filter, &mut lines[place(bottom)..place(top)]);
            top = bottom;
        }
    }
}

fn run(filter: &Filter, lines: &mut [i32]) {
    let order = filter.values.len().min(MOST);
    if order == 0 {
        return;
    }
    // From how much each step reflects to how much the last values count.
    let mut factors = [0i64; MOST];
    for (count, &value) in filter.values[..order].iter().enumerate() {
        let old = factors;
        for at in 0..count {
            let more = i128::from(value) * i128::from(old[count - 1 - at]);
            factors[at] = old[at].saturating_add((more >> 30) as i64);
        }
        factors[count] = value >> (30 - BITS);
    }
    let factors = &factors[..order];
    let mut past = [0i64; MOST];
    let mut step = |line: &mut i32| {
        let parts = factors.iter().zip(&past);
        let sum = parts.fold(0i64, |sum, (&factor, &past)| {
            sum.wrapping_add(factor.wrapping_mul(past))
        });
        let value = i64::from(*line).wrapping_sub(sum >> BITS);
        let value = value.clamp(-(1 << 30), 1 << 30);
        *line = value as i32;
        past.copy_within(..order - 1, 1);
        past[0] = value;
    };
    if filter.is_down {
        lines.iter_mut().rev().for_each(&mut step);
    } else {
        lines.iter_mut().for_each(&mut step);
    }
}
