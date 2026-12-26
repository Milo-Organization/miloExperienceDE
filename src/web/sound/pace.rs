//! Changes how many samples there are in a second, because the sound card always wants
//! the same number.

use super::Sample;
use super::waves::{ONE, cosine, sine};
use alloc::vec::Vec;

/// How many of them the sound card wants.
pub const RATE: u32 = 48_000;
/// The most places between two samples that have factors of their own.
const MOST_PLACES: u32 = 640;
/// How many samples on each side count for a new one.
const SIDE: usize = 8;
/// The highest part of the frequencies goes away, in parts of 1024. Otherwise it would
/// come back as something else.
const KEPT: i64 = 960;

pub struct Pace {
    /// How many old samples there are in a second.
    rate: u32,
    places: u32,
    side: usize,
    /// The factors for each place, one after the other.
    factors: Vec<i32>,
    past: Vec<Sample>,
    /// How far the next sample is from the one in the middle of `past`, in parts of
    /// `RATE`.
    next: u32,
}

impl Pace {
    pub fn new(rate: u32) -> Self {
        let places = RATE / gcd(rate, RATE);
        let places = places.min(MOST_PLACES);
        // With fewer new samples than old ones, each of them stands for more.
        let side = SIDE * rate.div_ceil(RATE) as usize;
        let mut pace = Self {
            rate,
            places,
            side,
            factors: Vec::new(),
            past: Vec::new(),
            next: 0,
        };
        if rate != RATE {
            for place in 0..places {
                pace.add_factors(place);
            }
        }
        pace.forget();
        pace
    }

    /// Something else comes next.
    pub fn forget(&mut self) {
        self.next = 0;
        self.past.clear();
        self.past.resize(self.side - 1, [0; 2]);
    }

    fn add_factors(&mut self, place: u32) {
        let (side, places) = (self.side as i64, i64::from(self.places));
        let kept = KEPT * i64::from(RATE) / i64::from(self.rate.max(RATE));
        // How far each old sample is from the new one, in parts of `places`.
        let distances = (1 - side..=side).map(|at| at * places - i64::from(place));
        let row = distances.map(|distance| {
            // A wave that has only frequencies up to a limit.
            let (part, whole) = (distance * kept, places * 2048);
            let wave = if part == 0 {
                i128::from(ONE)
            } else {
                /// One divided by a whole circle.
                const PART: i128 = 170_891_319;
                (i128::from(sine(part, whole)) * i128::from(whole) * PART / i128::from(part)) >> 30
            };
            // It gets smaller to both sides.
            let fade = i128::from(ONE + cosine(distance, 2 * side * places)) / 2;
            ((wave * fade) >> 30) as i64
        });
        let row: Vec<i64> = row.collect();
        // Silence has to stay silent, and what does not move stays the same.
        let sum: i64 = row.iter().sum();
        let row = row.iter().map(|factor| (factor << 24) / sum);
        self.factors.extend(row.map(|factor| factor as i32));
    }

    /// Adds old samples, and gives back the new ones that are ready.
    pub fn change(&mut self, old: &[Sample], new: &mut Vec<Sample>) {
        if self.rate == RATE {
            new.extend_from_slice(old);
            return;
        }
        self.past.extend_from_slice(old);
        let count = 2 * self.side;
        let mut first = 0;
        while let Some(old) = self.past.get(first..first + count) {
            let place = u64::from(self.next) * u64::from(self.places) / u64::from(RATE);
            let factors = &self.factors[place as usize * count..][..count];
            let mut sums = [1i64 << 23; 2];
            for (sample, &factor) in old.iter().zip(factors) {
                for (sum, &value) in sums.iter_mut().zip(sample) {
                    *sum += i64::from(value) * i64::from(factor);
                }
            }
            new.push(sums.map(|sum| {
                let value = sum >> 24;
                value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
            }));
            self.next += self.rate;
            first += (self.next / RATE) as usize;
            self.next %= RATE;
        }
        self.past.drain(..first.min(self.past.len()));
    }
}

fn gcd(one: u32, other: u32) -> u32 {
    if other == 0 {
        one
    } else {
        gcd(other, one % other)
    }
}
