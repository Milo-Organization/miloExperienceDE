//! Gives pictures another size, and keeps the parts that can be seen through.

use super::Picture;
use crate::picture::filled;
use alloc::vec::Vec;

/// The weights of the pixels that make a new one add up to this.
const WHOLE: u64 = 1 << 12;

/// Which pixels of a line make each new pixel, and how much of each.
struct Weights {
    /// The first one, and where its weights start.
    first: Vec<(u32, u32)>,
    weights: Vec<u16>,
}

impl Weights {
    fn new(from: usize, to: usize) -> Self {
        let mut first = Vec::with_capacity(to + 1);
        let mut weights = Vec::new();
        for place in 0..to {
            let begin = weights.len() as u32;
            if to < from {
                // The average of everything that the new pixel covers.
                let (start, end) = ((place * from) as u64, ((place + 1) * from) as u64);
                let to = to as u64;
                first.push(((start / to) as u32, begin));
                let mut left = WHOLE;
                for old in start / to..end.div_ceil(to) {
                    let part = end.min((old + 1) * to) - start.max(old * to);
                    let weight = (part * WHOLE / from as u64).min(left);
                    left -= weight;
                    weights.push(weight as u16);
                }
                if let Some(last) = weights.last_mut() {
                    *last += left as u16;
                }
            } else {
                // Between the two that are the nearest.
                let middle = ((2 * place + 1) * from) as i64 * WHOLE as i64 / (2 * to) as i64;
                let middle = (middle - WHOLE as i64 / 2).max(0) as u64;
                let old = (middle / WHOLE).min(from as u64 - 1);
                first.push((old as u32, begin));
                let rest = middle % WHOLE;
                if old + 1 < from as u64 && rest > 0 {
                    weights.extend([(WHOLE - rest) as u16, rest as u16]);
                } else {
                    weights.push(WHOLE as u16);
                }
            }
        }
        first.push((0, weights.len() as u32));
        Self { first, weights }
    }

    fn of(&self, place: usize) -> (usize, &[u16]) {
        let (first, start) = self.first[place];
        let end = self.first[place + 1].1;
        (first as usize, &self.weights[start as usize..end as usize])
    }
}

/// The parts of a pixel, where colors count only as much as they are solid.
fn split(pixel: u32) -> [u32; 4] {
    let alpha = pixel >> 24;
    let part = |shift: u32| (pixel >> shift & 0xFF) * alpha;
    [part(16), part(8), part(0), alpha * 255]
}

fn join([red, green, blue, alpha]: [u32; 4]) -> u32 {
    if alpha == 0 {
        return 0;
    }
    let part = |part: u32| (part * 255 + alpha / 2) / alpha;
    let part = |value: u32| part(value.min(alpha));
    ((alpha + 127) / 255) << 24 | part(red) << 16 | part(green) << 8 | part(blue)
}

pub fn resize(picture: &Picture, width: i32, height: i32) -> Option<Picture> {
    if (width, height) == (picture.width, picture.height) {
        return Some(picture.clone());
    }
    let mut result = Picture::empty(width, height)?;
    let (width, height) = (width as usize, height as usize);
    let (old_width, old_height) = (picture.width as usize, picture.height as usize);
    if picture.pixels.is_empty() || picture.pixels.len() < old_width * old_height {
        return None;
    }
    let across = Weights::new(old_width, width);
    let down = Weights::new(old_height, height);
    // Rows that have the new width already, as several new ones need them.
    let mut known: Vec<(usize, Vec<[u32; 4]>)> = Vec::new();
    let mut sums = filled([0u32; 4], width).ok()?;
    for (y, out) in result.pixels.chunks_exact_mut(width).enumerate() {
        let (first, weights) = down.of(y);
        sums.fill([(WHOLE / 2) as u32; 4]);
        for (step, &weight) in weights.iter().enumerate() {
            let old = first + step;
            let place = match known.iter().position(|(row, _)| *row == old) {
                Some(place) => place,
                None => {
                    // Large pictures only need each row once.
                    let mut row = if known.len() >= 2 {
                        known.remove(0).1
                    } else {
                        filled([0; 4], width).ok()?
                    };
                    let from = &picture.pixels[old * old_width..(old + 1) * old_width];
                    for (x, to) in row.iter_mut().enumerate() {
                        let (first, weights) = across.of(x);
                        let mut sum = [WHOLE as u32 / 2; 4];
                        for (&pixel, &weight) in from[first..].iter().zip(weights) {
                            let parts = split(pixel);
                            for (sum, part) in sum.iter_mut().zip(parts) {
                                *sum += part * u32::from(weight);
                            }
                        }
                        *to = sum.map(|sum| sum / WHOLE as u32);
                    }
                    known.push((old, row));
                    known.len() - 1
                }
            };
            for (sum, part) in sums.iter_mut().zip(&known[place].1) {
                for (sum, part) in sum.iter_mut().zip(part) {
                    *sum += part * u32::from(weight);
                }
            }
        }
        for (to, sum) in out.iter_mut().zip(&sums) {
            *to = join(sum.map(|sum| sum / WHOLE as u32));
        }
    }
    result.is_solid = picture.is_solid;
    Some(result)
}
