//! Finds the color that a person would name for a picture, to make all colors
//! of the desktop from.

use crate::picture::Picture;

/// When a picture has no color to speak of.
const NO_COLOR: u32 = 0x004A_6CF7;
/// How many parts the color wheel has here.
const HUES: usize = 36;

/// The pixels of one part of the wheel.
#[derive(Clone, Copy, Default)]
struct Bin {
    weight: u64,
    red: u64,
    green: u64,
    blue: u64,
}

/// The hue of a color, 0..3600, when `chroma` is not zero.
fn hue(red: i32, green: i32, blue: i32, most: i32, chroma: i32) -> i32 {
    let hue = if most == red {
        (green - blue) * 600 / chroma
    } else if most == green {
        (blue - red) * 600 / chroma + 1200
    } else {
        (red - green) * 600 / chroma + 2400
    };
    hue.rem_euclid(3600)
}

/// The most striking of the colors that cover a good part of the picture.
/// Gray, near black and near white do not count.
pub fn seed_of(picture: &Picture) -> u32 {
    let mut bins = [Bin::default(); HUES];
    // About 100000 pixels are enough to know.
    let step = (picture.pixels.len() / 100_000).max(1) | 1;
    let mut looked = 0u64;
    let mut colored = 0u64;
    for &pixel in picture.pixels.iter().step_by(step) {
        looked += 1;
        let [_, red, green, blue] = pixel.to_be_bytes().map(i32::from);
        let most = red.max(green).max(blue);
        let least = red.min(green).min(blue);
        let chroma = most - least;
        if most < 50 || least > 215 || chroma < 24 {
            continue;
        }
        colored += 1;
        // Strong colors count for much more than dull ones.
        let weight = (chroma * chroma) as u64;
        let bin = &mut bins[hue(red, green, blue, most, chroma) as usize * HUES / 3600];
        bin.weight += weight;
        bin.red += red as u64 * weight;
        bin.green += green as u64 * weight;
        bin.blue += blue as u64 * weight;
    }
    // Less than one pixel of 200 is no color of the picture.
    if colored * 200 < looked {
        return NO_COLOR;
    }
    let around = |i: usize| [bins[(i + HUES - 1) % HUES], bins[i], bins[(i + 1) % HUES]];
    let score = |i: usize| {
        let [before, this, after] = around(i);
        before.weight + 2 * this.weight + after.weight
    };
    let best = (0..HUES).max_by_key(|&i| score(i)).unwrap_or(0);
    let mut sum = Bin::default();
    for bin in around(best) {
        sum.weight += bin.weight;
        sum.red += bin.red;
        sum.green += bin.green;
        sum.blue += bin.blue;
    }
    if sum.weight == 0 {
        return NO_COLOR;
    }
    let average = |total: u64| (total / sum.weight) as u32;
    average(sum.red) << 16 | average(sum.green) << 8 | average(sum.blue)
}
