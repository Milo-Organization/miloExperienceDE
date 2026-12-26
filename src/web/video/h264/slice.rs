//! What stays the same for all blocks of a slice.

use super::header::{Header, Kind, Weight};
use super::references::Choice;
use super::sets::{Factors, Film, Style};
use alloc::vec::Vec;

pub struct Slice<'a> {
    pub film: &'a Film,
    pub style: &'a Style,
    pub header: &'a Header,
    pub factors: &'a Factors,
    /// The pictures that blocks can come from.
    pub choices: [Vec<Choice>; 2],
    /// Counts from one in each picture.
    pub number: u16,
    /// For each picture of the first list: how long it takes from there to this picture,
    /// when the way to the other picture is 256. Nothing if that cannot be said.
    times: Vec<Option<i32>>,
    /// Weights from the time, by both choices.
    weights: Vec<i32>,
}

/// How long it takes to `now` from `first`, where the way to `second` is 256.
fn time(now: i32, first: &Choice, second: &Choice) -> Option<i32> {
    let limit = |time: i32| time.clamp(-128, 127);
    let (part, all) = (
        limit(now.wrapping_sub(first.frame.order)),
        limit(second.frame.order.wrapping_sub(first.frame.order)),
    );
    if all == 0 || first.is_long {
        return None;
    }
    let step = (16384 + (all / 2).abs()) / all;
    Some(((part * step + 32) >> 6).clamp(-1024, 1023))
}

impl<'a> Slice<'a> {
    pub fn new(
        film: &'a Film,
        style: &'a Style,
        header: &'a Header,
        factors: &'a Factors,
        choices: [Vec<Choice>; 2],
        number: u16,
        order: i32,
    ) -> Self {
        let (mut times, mut weights) = (Vec::new(), Vec::new());
        if header.kind == Kind::Double {
            let [first, second] = &choices;
            times.extend(first.iter().map(|one| time(order, one, &second[0])));
            for one in first {
                weights.extend(second.iter().map(|two| {
                    let time = time(order, one, two).filter(|_| !two.is_long);
                    let weight = time.map_or(32, |time| time >> 2);
                    if (-64..=128).contains(&weight) {
                        weight
                    } else {
                        32
                    }
                }));
            }
        }
        Self {
            film,
            style,
            header,
            factors,
            choices,
            number,
            times,
            weights,
        }
    }

    /// See `times`.
    pub fn time(&self, choice: usize) -> Option<i32> {
        self.times[choice]
    }

    /// The weight for a block from one picture: how far to shift, and the weight.
    pub fn weight(&self, list: usize, choice: usize, plane: usize) -> Option<(u32, Weight)> {
        let weights = self.header.weights.as_ref()?;
        let weight = weights.all[list].get(choice)?[plane];
        Some((weights.shifts[plane.min(1)], weight))
    }

    /// The same for a block from two pictures.
    pub fn weights(&self, choices: [usize; 2], plane: usize) -> Option<(u32, Weight, Weight)> {
        if self.style.double_weights == 2 {
            let weight = self.weights[choices[0] * self.choices[1].len() + choices[1]];
            return (weight != 32).then_some((5, (64 - weight, 0), (weight, 0)));
        }
        let (shift, first) = self.weight(0, choices[0], plane)?;
        let (_, second) = self.weight(1, choices[1], plane)?;
        Some((shift, first, second))
    }
}
