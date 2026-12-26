//! Makes the left and the right side from what two channels have in common.

use super::bands::{Band, Bands};
use super::factors::Factors;
use super::header::Header;
use super::side::Half;
use super::values::Lines;

/// Factors, in parts of 2^30.
const ONE: i64 = 1 << 30;
/// One divided by the square root of two, and by the fourth root.
const ROOT: i64 = 759_250_125;
const FOURTH: i64 = 902_905_651;

fn times(value: i32, factor: i64) -> i32 {
    ((i64::from(value) * factor) >> 30) as i32
}

fn places(band: Band) -> impl Iterator<Item = usize> {
    (0..band.count).map(move |i| band.first + i * band.step)
}

/// How much of a band goes to the left and to the right.
fn shares(header: &Header, half: &Half, direction: u8) -> [i64; 2] {
    if header.is_first {
        // The left part is t / (1 + t), where t is the tangent of 15 degrees for each step.
        const LEFT: [i64; 7] = [
            0,
            226_908_345,
            393_016_785,
            536_870_912,
            680_725_039,
            846_833_479,
            ONE,
        ];
        let left = LEFT[usize::from(direction.min(6))];
        return [left, ONE - left];
    }
    let step = if half.storage & 1 != 0 { ROOT } else { FOURTH };
    let less = (0..direction.div_ceil(2)).fold(ONE, |less, _| (less * step) >> 30);
    match direction & 1 {
        0 => [ONE, less],
        _ => [less, ONE],
    }
}

/// Makes both sides of a band from their sum and their difference.
fn part(left: &mut Lines, right: &mut Lines, band: Band) {
    for place in places(band) {
        let (sum, rest) = (left[place], right[place]);
        left[place] = times(sum.saturating_add(rest), ROOT);
        right[place] = times(sum.saturating_sub(rest), ROOT);
    }
}

/// `half` and `factors` are those of the second channel.
pub fn split(
    header: &Header,
    half: &Half,
    factors: &Factors,
    bands: &Bands,
    [left, right]: &mut [Lines; 2],
) {
    if !header.has_directions {
        if header.is_sum {
            bands.of(half).for_each(|band| part(left, right, band));
        }
        return;
    }
    // Only bands above everything that the second channel has are there just once.
    let mut has_own = [false; 3];
    let count = bands.of(half).count();
    for (number, band) in (0..count).rev().zip(bands.of(half).rev()) {
        let has_values = places(band).any(|place| right[place] != 0);
        let (is_own, width) = if band.long.is_some() {
            has_own = [has_values || has_own.contains(&true); 3];
            (has_own[0], 1)
        } else {
            has_own[band.part] |= has_values;
            (has_own[band.part], 3)
        };
        // The highest ones have no factor, and use the one below.
        let is_highest = number + width >= count;
        let from = if is_highest { number - width } else { number };
        if !is_own && !factors.is_none[from] {
            let shares = shares(header, half, factors.values[from]);
            for place in places(band) {
                right[place] = times(left[place], shares[1]);
                left[place] = times(left[place], shares[0]);
            }
        } else if header.is_sum {
            part(left, right, band);
        }
    }
}
