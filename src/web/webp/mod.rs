//! Reads WebP pictures, both kinds, with see-through parts. Of pictures that
//! move, only the first one is there.

use crate::picture::{Picture, filled};
use alloc::vec::Vec;

mod filter;
mod lossless;
mod lossy;
mod predict;
mod tables;
mod transform;

const DAMAGED: &str = "it is damaged";
/// Larger ones would need too much memory.
const MOST: usize = 16 << 20;

pub fn is_webp(data: &[u8]) -> bool {
    data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")
}

/// The parts of a file, with four letters that say what they are.
struct Chunks<'a>(&'a [u8]);

impl<'a> Iterator for Chunks<'a> {
    type Item = (&'a [u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let (name, rest) = self.0.split_first_chunk()?;
        let (size, rest) = rest.split_first_chunk()?;
        let size = u32::from_le_bytes(*size) as usize;
        // Show what is there if the end is missing.
        let (content, after) = rest.split_at(size.min(rest.len()));
        self.0 = after.get(size % 2..).unwrap_or_default();
        Some((name, content))
    }
}

/// See-through parts get white behind them.
pub fn decode(data: &[u8]) -> Result<Picture, &'static str> {
    if !is_webp(data) {
        return Err(DAMAGED);
    }
    let mut alpha = None;
    let mut chunks = Chunks(&data[12..]);
    while let Some((name, content)) = chunks.next() {
        match name {
            b"ALPH" => alpha = Some(content),
            b"VP8 " => {
                let (width, height) = lossy::size(content)?;
                check(width, height)?;
                let alpha = alpha.map(|alpha| read_alpha(alpha, width, height));
                let planes = lossy::decode(content)?;
                let mut pixels = to_colors(&planes)?;
                if let Some(alpha) = alpha.transpose()? {
                    for (pixel, alpha) in pixels.iter_mut().zip(alpha) {
                        *pixel = on_white(*pixel, alpha);
                    }
                }
                return Ok(picture(width, height, pixels));
            }
            b"VP8L" => {
                let (width, height, has_alpha) = lossless::size(content)?;
                check(width, height)?;
                let mut pixels = lossless::decode(content)?;
                for pixel in &mut pixels {
                    let alpha = if has_alpha { (*pixel >> 24) as u8 } else { 255 };
                    *pixel = on_white(*pixel, alpha);
                }
                return Ok(picture(width, height, pixels));
            }
            // A picture of several, which has parts of its own.
            b"ANMF" => chunks = Chunks(content.get(16..).ok_or(DAMAGED)?),
            _ => {}
        }
    }
    Err(DAMAGED)
}

fn check(width: usize, height: usize) -> Result<(), &'static str> {
    match width * height {
        0 => Err(DAMAGED),
        count if count > MOST => Err("it is too large"),
        _ => Ok(()),
    }
}

fn picture(width: usize, height: usize, pixels: Vec<u32>) -> Picture {
    Picture {
        width: width as u32,
        height: height as u32,
        pixels,
    }
}

fn on_white(color: u32, alpha: u8) -> u32 {
    let alpha = u32::from(alpha);
    let [_, red, green, blue] = color.to_be_bytes().map(|part| {
        let part = u32::from(part) * alpha + 255 * (255 - alpha);
        (part + 127) / 255
    });
    red << 16 | green << 8 | blue
}

/// How solid each pixel of a lossy picture is.
fn read_alpha(data: &[u8], width: usize, height: usize) -> Result<Vec<u8>, &'static str> {
    let (&kind, data) = data.split_first().ok_or(DAMAGED)?;
    let mut alpha = filled(0, width * height)?;
    match kind & 3 {
        0 => alpha.copy_from_slice(data.get(..width * height).ok_or(DAMAGED)?),
        1 => {
            let pixels = lossless::decode_plain(data, width, height)?;
            for (alpha, pixel) in alpha.iter_mut().zip(pixels) {
                *alpha = (pixel >> 8) as u8;
            }
        }
        _ => return Err(DAMAGED),
    }
    let way = kind >> 2 & 3;
    if way == 0 {
        return Ok(alpha);
    }
    for place in 0..alpha.len() {
        let (x, y) = (place % width, place / width);
        let left = |alpha: &[u8]| alpha[place - 1];
        let top = |alpha: &[u8]| alpha[place - width];
        let guess = match (x, y, way) {
            (0, 0, _) => 0,
            (_, 0, _) => left(&alpha),
            (0, _, _) => top(&alpha),
            (_, _, 1) => left(&alpha),
            (_, _, 2) => top(&alpha),
            _ => {
                let sum = i32::from(left(&alpha)) + i32::from(top(&alpha));
                let corner = i32::from(alpha[place - width - 1]);
                (sum - corner).clamp(0, 255) as u8
            }
        };
        alpha[place] = alpha[place].wrapping_add(guess);
    }
    Ok(alpha)
}

/// Turns brightness and colors into red, green and blue. The colors only have a
/// quarter of the pixels, so the ones in between come from the four nearest.
fn to_colors(planes: &lossy::Planes) -> Result<Vec<u32>, &'static str> {
    let (width, height) = (planes.width, planes.height);
    let mut pixels = filled(0, width * height)?;
    let last = (width.div_ceil(2) - 1, height.div_ceil(2) - 1);
    // The nearest one, and the one on the other side.
    let near = |place: usize, last: usize| {
        let nearest = place / 2;
        let other = if place.is_multiple_of(2) {
            nearest.saturating_sub(1)
        } else {
            (nearest + 1).min(last)
        };
        (nearest, other)
    };
    for y in 0..height {
        let (row, other_row) = near(y, last.1);
        for x in 0..width {
            let (column, other_column) = near(x, last.0);
            let color = |plane: &predict::Plane| {
                let get = |x, y| i32::from(plane.pixels[plane.at(x, y)]);
                let sides = get(other_column, row) + get(column, other_row);
                (9 * get(column, row) + 3 * sides + get(other_column, other_row) + 8) >> 4
            };
            let (blue, red) = (color(&planes.blue), color(&planes.red));
            let light = i32::from(planes.luma.pixels[planes.luma.at(x, y)]);
            // Numbers for television, in parts of 16384, with 6 bits left.
            let part = |value: i32, factor: i32| (value * factor) >> 8;
            let light = part(light, 19077);
            let whole = |value: i32| (value >> 6).clamp(0, 255) as u32;
            let r = whole(light + part(red, 26149) - 14234);
            let g = whole(light - part(blue, 6419) - part(red, 13320) + 8708);
            let b = whole(light + part(blue, 33050) - 17685);
            pixels[y * width + x] = r << 16 | g << 8 | b;
        }
    }
    Ok(pixels)
}
