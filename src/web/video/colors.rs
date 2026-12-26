//! Makes pixels from light and colors. Films have the light of each pixel, but colors only
//! for every fourth one, as eyes hardly see that.

use super::h264::Look;
use super::h264::frame::Frame;
use crate::pictures::{Picture, SOLID};
use alloc::vec;
use alloc::vec::Vec;

/// How much light and both colors count for red, green and blue, in parts of 2^16.
struct Formula {
    /// What black is.
    black: i32,
    light: i32,
    red: i32,
    green: (i32, i32),
    blue: i32,
}

impl Formula {
    fn new(look: &Look, height: usize) -> Self {
        // Large films have another formula than small ones, unless they say something else.
        let is_new = match look.matrix {
            1 => true,
            5 | 6 => false,
            _ => height >= 720,
        };
        let (red, green, blue) = match (is_new, look.is_full) {
            (true, false) => (117_489, (-13_975, -34_925), 138_438),
            (false, false) => (104_597, (-25_675, -53_279), 132_201),
            (true, true) => (103_206, (-12_276, -30_679), 121_609),
            (false, true) => (91_881, (-22_554, -46_802), 116_130),
        };
        Self {
            black: if look.is_full { 0 } else { 16 },
            light: if look.is_full { 65_536 } else { 76_309 },
            red,
            green,
            blue,
        }
    }

    fn pixel(&self, light: u8, blue: u8, red: u8) -> u32 {
        let light = (i32::from(light) - self.black) * self.light + (1 << 15);
        let (blue, red) = (i32::from(blue) - 128, i32::from(red) - 128);
        let part = |sum: i32| (sum >> 16).clamp(0, 255) as u32;
        let green = part(light + self.green.0 * blue + self.green.1 * red);
        SOLID | part(light + self.red * red) << 16 | green << 8 | part(light + self.blue * blue)
    }
}

/// Where a pixel is between two of the film: the first one, and how much of 256 the second
/// one counts.
type Between = (u32, u32);

/// Finds that for so many pixels in a row. `first` is where the film starts, and `from` how
/// many it has.
fn places(count: usize, first: usize, from: usize) -> Vec<Between> {
    let step = |at: usize| {
        // The middle of the pixel, in parts of 256.
        let middle = ((2 * at as u64 + 1) * from as u64 * 128) / count as u64;
        let place = (middle as i64 - 128).clamp(0, (from as i64 - 1) * 256);
        (first as u32 + (place >> 8) as u32, (place & 255) as u32)
    };
    (0..count).map(step).collect()
}

/// A line of the film between two of its lines, and then between its pixels.
struct Line {
    joined: Vec<u8>,
    /// Which one it is already.
    known: Option<Between>,
    out: Vec<u8>,
}

fn mix(one: u8, two: u8, share: u32) -> u8 {
    ((u32::from(one) * (256 - share) + u32::from(two) * share + 128) >> 8) as u8
}

impl Line {
    fn new(stride: usize, width: usize) -> Self {
        Self {
            joined: vec![0; stride],
            known: None,
            out: vec![0; width],
        }
    }

    fn read(&mut self, data: &[u8], line: Between, across: &[Between]) {
        if self.known.replace(line) == Some(line) {
            return;
        }
        let stride = self.joined.len();
        let start = line.0 as usize * stride;
        let one = &data[start..start + stride];
        if line.1 == 0 {
            self.joined.copy_from_slice(one);
        } else {
            let two = &data[start + stride..start + 2 * stride];
            for ((out, &one), &two) in self.joined.iter_mut().zip(one).zip(two) {
                *out = mix(one, two, line.1);
            }
        }
        for (out, &(at, share)) in self.out.iter_mut().zip(across) {
            let at = at as usize;
            *out = if share == 0 {
                self.joined[at]
            } else {
                mix(self.joined[at], self.joined[at + 1], share)
            };
        }
    }
}

/// Makes a picture of any size.
pub fn picture(frame: &Frame, look: &Look, width: usize, height: usize) -> Option<Picture> {
    let [light, blue, red] = &frame.planes;
    let [left, right, top, bottom] = look.cut;
    let size = (light.width - left - right, light.height - top - bottom);
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(width * height).ok()?;
    let formula = Formula::new(look, size.1);
    let across = places(width, left, size.0);
    let down = places(height, top, size.1);
    let color_across = places(width, left / 2, size.0.div_ceil(2));
    let color_down = places(height, top / 2, size.1.div_ceil(2));
    let mut lights = Line::new(light.width, width);
    let mut colors = [blue, red].map(|plane| Line::new(plane.width, width));
    for (&line, &color_line) in down.iter().zip(&color_down) {
        lights.read(&light.data, line, &across);
        for (line, plane) in colors.iter_mut().zip([blue, red]) {
            line.read(&plane.data, color_line, &color_across);
        }
        let colors = colors[0].out.iter().zip(&colors[1].out);
        let line = lights.out.iter().zip(colors);
        pixels.extend(line.map(|(&light, (&blue, &red))| formula.pixel(light, blue, red)));
    }
    Some(Picture {
        width: width as i32,
        height: height as i32,
        pixels,
        is_solid: true,
    })
}
