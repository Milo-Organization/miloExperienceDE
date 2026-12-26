//! Puts the 32 bands together again.

use super::tables::WINDOW;
use crate::sound::waves::cosine;
use alloc::boxed::Box;

/// The filter for one speaker.
pub struct Filter {
    /// What the last 16 moments left behind, 64 numbers for each.
    past: Box<[[i32; 64]; 16]>,
    /// Where the newest one is.
    now: usize,
}

/// How much each band adds to a wave. The upper half of the bands adds the same, but
/// upside down in every second wave.
pub struct Turns(Box<[[i32; 16]; 32]>);

impl Turns {
    pub fn new() -> Self {
        let turn = |wave: usize, band: usize| cosine((wave * (2 * band + 1)) as i64, 128) as i32;
        Self(Box::new(core::array::from_fn(|wave| {
            core::array::from_fn(|band| turn(wave, band))
        })))
    }
}

impl Filter {
    pub fn new() -> Self {
        Self {
            past: Box::new([[0; 64]; 16]),
            now: 0,
        }
    }

    /// Makes 32 samples from one moment.
    pub fn add(&mut self, turns: &Turns, bands: &[i32; 32]) -> [i16; 32] {
        let both: [[i64; 16]; 2] = [1, -1].map(|sign| {
            core::array::from_fn(|i| i64::from(bands[i]) + sign * i64::from(bands[31 - i]))
        });
        let waves: [i32; 32] = core::array::from_fn(|wave| {
            let parts = both[wave % 2].iter().zip(&turns.0[wave]);
            let sum: i64 = parts
                .map(|(&band, &turn)| (band * i64::from(turn)) >> 6)
                .sum();
            (sum >> 24).clamp(i32::MIN.into(), i32::MAX.into()) as i32
        });
        self.now = (self.now + 15) % 16;
        let newest = &mut self.past[self.now];
        for (i, value) in newest.iter_mut().enumerate() {
            // The waves are the same forwards and backwards.
            *value = match i + 16 {
                n @ 0..32 => waves[n],
                32 => 0,
                n @ 33..64 => waves[64 - n].saturating_neg(),
                n => waves[n - 64].saturating_neg(),
            };
        }
        let mut sums = [0i64; 32];
        for (i, window) in WINDOW.as_chunks::<32>().0.iter().enumerate() {
            // It takes the first half of one, and then the second half of the next.
            let past = &self.past[(self.now + i) % 16];
            let past = &past[i % 2 * 32..][..32];
            for ((sum, &value), &factor) in sums.iter_mut().zip(past).zip(window) {
                *sum += i64::from(value) * i64::from(factor);
            }
        }
        // They had 42 bits after the point, and a sample has 15.
        sums.map(|sum| ((sum + (1 << 26)) >> 27).clamp(i16::MIN.into(), i16::MAX.into()) as i16)
    }
}
