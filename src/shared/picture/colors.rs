//! Puts the planes of a picture together: smooth enlarging of the color planes
//! and the change from YCbCr to RGB.

use super::{Picture, filled};
use alloc::vec::Vec;

/// One of the up to three layers of a picture.
pub struct Plane {
    pub samples: Vec<u8>,
    /// How many samples one row of memory has.
    pub stride: usize,
    /// The part that is the picture.
    pub width: usize,
    pub height: usize,
    /// How many picture pixels one sample covers, 1 or 2.
    pub step_x: usize,
    pub step_y: usize,
}

impl Plane {
    fn row(&self, y: usize) -> &[u8] {
        let y = y.min(self.height - 1);
        &self.samples[y * self.stride..y * self.stride + self.width]
    }

    /// The samples of one row of the picture, enlarged. A new sample is three
    /// parts of the nearest one and one part of the next, both ways.
    fn line(&self, y: usize, mixed: &mut [u16], to: &mut [u8]) {
        let near = y / self.step_y;
        let far = match (self.step_y, y % 2) {
            (1, _) => near,
            (_, 0) => near.saturating_sub(1),
            _ => near + 1,
        };
        let (near, far) = (self.row(near), self.row(far));
        for ((value, &one), &two) in mixed.iter_mut().zip(near).zip(far) {
            *value = 3 * u16::from(one) + u16::from(two);
        }
        let mixed = &mixed[..self.width];
        if self.step_x == 1 {
            for (pixel, &value) in to.iter_mut().zip(mixed) {
                *pixel = ((value + 2) >> 2) as u8;
            }
            return;
        }
        // The two halves round differently, so that nothing gets lighter.
        let (even, odd) = if self.step_y == 1 { (4, 8) } else { (8, 7) };
        let last = mixed.len() - 1;
        for (x, pixel) in to.iter_mut().enumerate() {
            let i = (x / 2).min(last);
            let (next, round) = if x % 2 == 0 {
                (i.saturating_sub(1), even)
            } else {
                ((i + 1).min(last), odd)
            };
            *pixel = ((3 * mixed[i] + mixed[next] + round) >> 4) as u8;
        }
    }
}

/// Makes pixels of one gray plane, or of three planes that are RGB or YCbCr.
pub fn assemble(
    planes: &[Plane],
    width: usize,
    height: usize,
    is_rgb: bool,
) -> Result<Picture, &'static str> {
    let mut pixels = filled(0u32, width * height)?;
    let mut mixed = filled(0u16, width + 16)?;
    let mut lines = [
        filled(0u8, width)?,
        filled(0u8, width)?,
        filled(0u8, width)?,
    ];
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        for (plane, line) in planes.iter().zip(&mut lines) {
            plane.line(y, &mut mixed, line);
        }
        let [one, two, three] = &lines;
        if planes.len() == 1 {
            for (pixel, &gray) in row.iter_mut().zip(one) {
                *pixel = u32::from(gray) * 0x01_0101;
            }
            continue;
        }
        let samples = one.iter().zip(two).zip(three);
        for (pixel, ((&one, &two), &three)) in row.iter_mut().zip(samples) {
            let (red, green, blue) = if is_rgb {
                (i32::from(one), i32::from(two), i32::from(three))
            } else {
                let light = (i32::from(one) << 16) + 32768;
                let (blue, red) = (i32::from(two) - 128, i32::from(three) - 128);
                (
                    (light + 91881 * red) >> 16,
                    (light - 22554 * blue - 46802 * red) >> 16,
                    (light + 116130 * blue) >> 16,
                )
            };
            let limit = |value: i32| value.clamp(0, 255) as u32;
            *pixel = limit(red) << 16 | limit(green) << 8 | limit(blue);
        }
    }
    Ok(Picture {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}
