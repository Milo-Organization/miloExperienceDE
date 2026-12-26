//! Milo himself: his photo as the head, on a small drawn body that runs.

use crate::picture::{Picture, jpeg};
use crate::scale;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};

/// Milo, and below him the same size again: white where he is, black around him.
const FILE: &[u8] = include_bytes!("../../pictures/milo.jpg");
const HEAD: i32 = 66;
const FUR: u32 = 0x00EE_E9E1;
/// For the legs that are further away, and for his ears.
const SHADED: u32 = 0x00CF_C8BC;

pub struct Milo {
    /// The top byte of each pixel is how much of that is him.
    head: Option<Vec<u32>>,
}

impl Milo {
    pub fn new() -> Self {
        let head = jpeg::decode(FILE).ok().and_then(|both| {
            let half = (both.width * both.height / 2) as usize;
            let (above, below) = both.pixels.split_at_checked(half)?;
            let part = |pixels: &[u32]| {
                let whole = Picture {
                    width: both.width,
                    height: both.height / 2,
                    pixels: pixels.to_vec(),
                };
                let small = scale::cover(&whole, HEAD as u32, HEAD as u32);
                (!small.pixels.is_empty()).then_some(small)
            };
            let (head, share) = (part(above)?, part(below)?);
            let pixels = head.pixels.iter().zip(&share.pixels);
            Some(
                pixels
                    .map(|(head, share)| head & 0x00FF_FFFF | share << 24)
                    .collect(),
            )
        });
        Self { head }
    }

    /// `x` is his left side, and `y` the ground below his paws. `way` is how far he
    /// has run, which moves his legs.
    pub fn draw(&self, canvas: &mut Canvas, (x, y): (i32, i32), way: i64, pose: Pose) {
        // One round of the legs takes 110 pixels, in 64 parts.
        let phase = (way * 64 / 110 % 64) as i32;
        let (bob, tail) = match pose {
            Pose::Stands => (0, 0),
            Pose::Runs => (wave(phase * 2) / 40, wave(phase * 2) / 10),
            Pose::Rises => (0, -8),
            Pose::Falls => (0, 10),
        };
        let body = y - 40 + bob;
        // The tail, as a row of circles that get smaller.
        for place in 0..24 {
            let up = place * place / 27 + place * (4 - tail / 4) / 6;
            let across = x + 8 - place * 2 / 3;
            canvas.circle(across, body + 8 - up, 5 - place / 10, FUR, 256);
        }
        let legs = [(14, 0), (54, 24), (22, 32), (62, 56)];
        for (place, (at, shift)) in legs.into_iter().enumerate() {
            let (forward, up) = match pose {
                Pose::Stands => (0, 0),
                Pose::Runs => (
                    wave(phase + shift) / 9,
                    (wave(phase + shift + 16) / 12).max(0),
                ),
                // Stretched out in the air.
                Pose::Rises => (if at > 40 { 12 } else { -12 }, 7),
                Pose::Falls => (if at > 40 { 9 } else { -5 }, 2),
            };
            let color = if place < 2 { SHADED } else { FUR };
            let (top, bottom) = (body + 18, y - up);
            let steps = 6;
            for step in 0..=steps {
                let across = x + at + forward * step / steps;
                let down = top + (bottom - 5 - top) * step / steps;
                canvas.circle(across, down, 6 - step / 4, color, 256);
            }
            canvas.round(
                Area::new(x + at + forward - 5, bottom - 8, 14, 8),
                4,
                color,
                256,
            );
        }
        canvas.round(Area::new(x + 2, body, 72, 28), 14, FUR, 256);
        self.draw_head(canvas, x + 40, body - 40 + bob);
    }

    fn draw_head(&self, canvas: &mut Canvas, x: i32, y: i32) {
        let Some(head) = &self.head else {
            // Without his photo, he still has a face.
            canvas.circle(x + 33, y + 33, 26, FUR, 256);
            canvas.circle(x + 46, y + 28, 3, 0, 256);
            return canvas.circle(x + 58, y + 38, 5, 0, 256);
        };
        canvas.blend(Area::new(x, y, HEAD, HEAD), head, HEAD as usize);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Stands,
    Runs,
    Rises,
    Falls,
}

/// A sine with 64 parts for one round, up to 100.
fn wave(phase: i32) -> i32 {
    let part = phase.rem_euclid(32);
    // Close enough to a sine: a parabola for each half.
    let height = part * (32 - part) * 100 / 256;
    if phase.rem_euclid(64) < 32 {
        height
    } else {
        -height
    }
}
