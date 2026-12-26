//! What lossless WebP does to pixels, so that they need less room, and back.

use crate::picture::filled;
use alloc::vec::Vec;

/// Settings for squares of a picture.
pub struct Blocks {
    pub pixels: Vec<u32>,
    /// The size of the squares, as a power of two.
    pub shift: usize,
    pub columns: usize,
}

impl Blocks {
    fn get(&self, x: usize, y: usize) -> u32 {
        self.pixels[(y >> self.shift) * self.columns + (x >> self.shift)]
    }
}

pub enum Transform {
    /// Only what is different from a guess is there.
    Guess(Blocks),
    /// Red and blue follow the other colors a bit.
    Color(Blocks),
    /// Red and blue are without green.
    Green,
    /// Places in a list of colors. Small ones share a pixel.
    Palette { colors: Vec<u32>, shift: usize },
}

/// Adds all four parts of two colors on their own.
pub fn add(one: u32, two: u32) -> u32 {
    let first = (one & 0xFF00_FF00).wrapping_add(two & 0xFF00_FF00);
    let second = (one & 0x00FF_00FF).wrapping_add(two & 0x00FF_00FF);
    first & 0xFF00_FF00 | second & 0x00FF_00FF
}

fn average(one: u32, two: u32) -> u32 {
    (one & two) + (((one ^ two) & 0xFEFE_FEFE) >> 1)
}

/// Does something with each of the four parts of three colors.
fn each(one: u32, two: u32, three: u32, action: impl Fn(i32, i32, i32) -> i32) -> u32 {
    let (one, two, three) = (one.to_be_bytes(), two.to_be_bytes(), three.to_be_bytes());
    u32::from_be_bytes(core::array::from_fn(|part| {
        let new = action(one[part].into(), two[part].into(), three[part].into());
        new.clamp(0, 255) as u8
    }))
}

fn guess(mode: u32, left: u32, top: u32, corner: u32, right: u32) -> u32 {
    match mode {
        1 => left,
        2 => top,
        3 => right,
        4 => corner,
        5 => average(average(left, right), top),
        6 => average(left, corner),
        7 => average(left, top),
        8 => average(corner, top),
        9 => average(top, right),
        10 => average(average(left, corner), average(top, right)),
        11 => {
            // Whichever is nearer to what a slope would be.
            let far = |one: u32, two: u32| -> u32 {
                let parts = one.to_be_bytes().into_iter().zip(two.to_be_bytes());
                parts.map(|(one, two)| u32::from(one.abs_diff(two))).sum()
            };
            if far(top, corner) < far(left, corner) {
                left
            } else {
                top
            }
        }
        12 => each(left, top, corner, |left, top, corner| left + top - corner),
        13 => {
            let middle = average(left, top);
            each(middle, corner, 0, |middle, corner, _| {
                middle + (middle - corner) / 2
            })
        }
        _ => 0xFF00_0000,
    }
}

/// How much of a color another one takes with it.
fn follow(part: u32, color: u32) -> u32 {
    let (part, color) = (i32::from(part as u8 as i8), i32::from(color as u8 as i8));
    ((part * color) >> 5) as u32
}

impl Transform {
    pub fn undo(
        &self,
        mut pixels: Vec<u32>,
        width: usize,
        height: usize,
    ) -> Result<Vec<u32>, &'static str> {
        match self {
            Self::Guess(blocks) => {
                for y in 0..height {
                    for x in 0..width {
                        let place = y * width + x;
                        let guess = match (x, y) {
                            (0, 0) => 0xFF00_0000,
                            (_, 0) => pixels[place - 1],
                            (0, _) => pixels[place - width],
                            _ => {
                                let above = place - width;
                                // After the last one of a row comes the first one
                                // of the next row.
                                let mode = blocks.get(x, y) >> 8 & 15;
                                guess(
                                    mode,
                                    pixels[place - 1],
                                    pixels[above],
                                    pixels[above - 1],
                                    pixels[above + 1],
                                )
                            }
                        };
                        pixels[place] = add(pixels[place], guess);
                    }
                }
            }
            Self::Color(blocks) => {
                for (place, pixel) in pixels.iter_mut().enumerate() {
                    let block = blocks.get(place % width, place / width);
                    let green = *pixel >> 8;
                    let red = (*pixel >> 16).wrapping_add(follow(block, green)) & 0xFF;
                    let blue = pixel
                        .wrapping_add(follow(block >> 8, green))
                        .wrapping_add(follow(block >> 16, red))
                        & 0xFF;
                    *pixel = *pixel & 0xFF00_FF00 | red << 16 | blue;
                }
            }
            Self::Green => {
                for pixel in &mut pixels {
                    let green = *pixel >> 8 & 0xFF;
                    *pixel = add(*pixel, green << 16 | green);
                }
            }
            Self::Palette { colors, shift } => {
                let packed = width.div_ceil(1 << shift);
                let bits = 8 >> shift;
                let mut result = filled(0, width * height)?;
                for (place, pixel) in result.iter_mut().enumerate() {
                    let (x, y) = (place % width, place / width);
                    let group = pixels[y * packed + (x >> shift)] >> 8 & 0xFF;
                    let inside = x & ((1 << shift) - 1);
                    let color = group >> (inside * bits) & ((1 << bits) - 1);
                    *pixel = colors.get(color as usize).copied().unwrap_or(0);
                }
                return Ok(result);
            }
        }
        Ok(pixels)
    }
}
