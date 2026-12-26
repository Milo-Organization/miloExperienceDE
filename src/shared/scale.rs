//! Makes a picture fill a screen: smaller with averages of areas, bigger with a
//! bicubic curve that keeps a little sharpness. All in whole numbers.

use crate::picture::{MOST_PIXELS, Picture, filled};
use alloc::vec::Vec;

/// Positions have this many bits after the point.
const ONE: i64 = 1 << 16;
/// The weights of the pixels that make one new pixel add up to this.
const WHOLE: i64 = 1 << 14;
/// How much the curve swings out, in 1/256. A little more than the usual 128,
/// which makes photos a bit crisper.
const SHARPNESS: i64 = 150;

/// Which pixels of a line make each new pixel, and how much of each.
struct Weights {
    /// How many weights every new pixel has.
    taps: usize,
    first: Vec<usize>,
    weights: Vec<i32>,
}

/// The bicubic curve at a distance (16 bits after the point), in 1/65536.
fn curve(distance: i64) -> i64 {
    let a = SHARPNESS * ONE / 256;
    let x = distance.abs();
    let x2 = x * x / ONE;
    let x3 = x2 * x / ONE;
    if x < ONE {
        ((2 * ONE - a) * x3 - (3 * ONE - a) * x2) / ONE + ONE
    } else if x < 2 * ONE {
        -a * (x3 - 5 * x2 + 8 * x - 4 * ONE) / ONE
    } else {
        0
    }
}

impl Weights {
    /// For `count` new pixels from the part of a line of `length` pixels that
    /// starts at `start` and is `span` long (both with 16 bits after the point).
    fn new(length: usize, start: i64, span: i64, count: usize) -> Result<Self, &'static str> {
        let step = span / count as i64;
        let is_smaller = step > ONE;
        let taps = if is_smaller {
            (step / ONE) as usize + 2
        } else {
            4
        };
        let mut first = filled(0, count)?;
        let mut weights = filled(0i32, count * taps)?;
        let last = length as i64 - 1;
        for i in 0..count {
            let left = start + span * i as i64 / count as i64;
            let right = start + span * (i as i64 + 1) / count as i64;
            // The first pixel that counts, which can be outside of the line.
            let middle = (left + right) / 2 - ONE / 2;
            let from = if is_smaller {
                left.div_euclid(ONE)
            } else {
                middle.div_euclid(ONE) - 1
            };
            let base = from.clamp(0, (length as i64 - taps as i64).max(0));
            first[i] = base as usize;
            let row = &mut weights[i * taps..(i + 1) * taps];
            let mut total = 0;
            let mut largest = 0;
            for k in 0..taps {
                let at = from + k as i64;
                let weight = if is_smaller {
                    let covered = right.min((at + 1) * ONE) - left.max(at * ONE);
                    covered.max(0) * WHOLE / (right - left).max(1)
                } else {
                    curve(at * ONE - middle) * WHOLE / ONE
                };
                // Pixels over the edge count as the one at the edge.
                let slot = (at.clamp(0, last) - base).clamp(0, taps as i64 - 1) as usize;
                row[slot] += weight as i32;
                total += weight;
                if row[slot] > row[largest] {
                    largest = slot;
                }
            }
            row[largest] += (WHOLE - total) as i32;
        }
        Ok(Self {
            taps,
            first,
            weights,
        })
    }
}

/// Fills the size with the middle of the picture, and cuts off what is too
/// much. Returns an empty picture if there is nothing to show or no memory.
pub fn cover(picture: &Picture, width: u32, height: u32) -> Picture {
    resize(picture, width, height).unwrap_or_default()
}

fn resize(picture: &Picture, width: u32, height: u32) -> Result<Picture, &'static str> {
    let (from_width, from_height) = (picture.width as usize, picture.height as usize);
    let (width, height) = (width as usize, height as usize);
    let total = width as u64 * height as u64;
    if total == 0
        || total > MOST_PIXELS
        || width.max(height) > 32768
        || from_width == 0
        || from_height == 0
        || (from_width as u64 * from_height as u64) > picture.pixels.len() as u64
        || from_width.max(from_height) > 65535
    {
        return Err("nothing to scale");
    }
    let mut span_x = from_width as i64 * ONE;
    let mut span_y = from_height as i64 * ONE;
    if from_width as u64 * height as u64 > width as u64 * from_height as u64 {
        span_x = span_y * width as i64 / height as i64;
    } else {
        span_y = span_x * height as i64 / width as i64;
    }
    let start_x = (from_width as i64 * ONE - span_x) / 2;
    let start_y = (from_height as i64 * ONE - span_y) / 2;
    let across = Weights::new(from_width, start_x, span_x, width)?;
    let down = Weights::new(from_height, start_y, span_y, height)?;

    // Rows that are already scaled across, with 4 more bits, in a ring.
    let kept = down.taps;
    let mut rows = filled([0i16; 3], width * kept)?;
    let mut ready = filled(usize::MAX, kept)?;
    let mut pixels = filled(0u32, width * height)?;
    let mut sums = filled([0i32; 3], width)?;
    for (y, out) in pixels.chunks_exact_mut(width).enumerate() {
        sums.fill([1 << 17; 3]);
        for k in 0..kept {
            let weight = down.weights[y * kept + k];
            let source = down.first[y] + k;
            if weight == 0 || source >= from_height {
                continue;
            }
            let slot = source % kept;
            let row = &mut rows[slot * width..(slot + 1) * width];
            if ready[slot] != source {
                ready[slot] = source;
                scale_row(
                    &picture.pixels[source * from_width..][..from_width],
                    &across,
                    row,
                );
            }
            for (sum, value) in sums.iter_mut().zip(row) {
                for channel in 0..3 {
                    sum[channel] += i32::from(value[channel]) * weight;
                }
            }
        }
        for (pixel, sum) in out.iter_mut().zip(&sums) {
            let [red, green, blue] = sum.map(|value| (value >> 18).clamp(0, 255) as u32);
            *pixel = red << 16 | green << 8 | blue;
        }
    }
    Ok(Picture {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

fn scale_row(source: &[u32], across: &Weights, row: &mut [[i16; 3]]) {
    let taps = across.taps;
    for (x, value) in row.iter_mut().enumerate() {
        let mut sum = [1 << 9; 3];
        let start = across.first[x];
        let weights = &across.weights[x * taps..(x + 1) * taps];
        for (&pixel, &weight) in source[start..].iter().zip(weights) {
            sum[0] += (pixel >> 16 & 0xFF) as i32 * weight;
            sum[1] += (pixel >> 8 & 0xFF) as i32 * weight;
            sum[2] += (pixel & 0xFF) as i32 * weight;
        }
        *value = sum.map(|channel: i32| (channel >> 10) as i16);
    }
}
