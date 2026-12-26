//! Sines, cosines and roots in whole numbers. Programs have no fast way to use others.

use alloc::vec::Vec;

/// What stands for one.
pub const ONE: i64 = 1 << 30;

/// The cosine of a part of a circle, as in `part` / `whole`.
pub fn cosine(part: i64, whole: i64) -> i64 {
    /// A whole circle, in parts of 2^60.
    const CIRCLE: i128 = 0x6487_ED51_10B4_611A;

    // Everything can be found in the first quarter.
    let part = part.rem_euclid(whole);
    let part = part.min(whole - part);
    let is_negative = part * 4 > whole;
    // Counted in halves, so that it stays exact.
    let part = if is_negative {
        whole - part * 2
    } else {
        part * 2
    };
    let angle = CIRCLE * i128::from(part) / (2 * i128::from(whole));
    let square = (angle * angle) >> 60;
    // The series of the cosine: each part follows from the one before.
    let (mut sum, mut next) = (0, 1i128 << 60);
    for n in (1..24).step_by(2) {
        sum += next;
        next = -(((next * square) >> 60) / (n * (n + 1)));
    }
    let value = ((sum + (1 << 29)) >> 30) as i64;
    if is_negative { -value } else { value }
}

pub fn sine(part: i64, whole: i64) -> i64 {
    cosine(part * 4 - whole, whole * 4)
}

/// The third root of each number up to one of them, in parts of 2^24.
pub fn roots(largest: usize) -> Vec<u32> {
    // Each root is a bit larger than the one before.
    let mut root = 0u64;
    let roots = (0..=largest as u128).map(|value| {
        let goal = value << 72;
        let is_low = |root: u64| u128::from(root).pow(3) <= goal;
        for bit in (0..25).rev() {
            if is_low(root + (1 << bit)) {
                root += 1 << bit;
            }
        }
        root as u32
    });
    roots.collect()
}
