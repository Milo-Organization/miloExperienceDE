//! The soft background of glass. The picture gets four times smaller, then up
//! to three passes of averages make it soft, which looks almost like a
//! Gaussian.
//!
//! A color is kept as three numbers of 10 bits in one `u64`, 20 bits apart, so
//! that all three can be added and multiplied at once.

/// The lowest bit of each channel.
pub const ONES: u64 = 1 << 40 | 1 << 20 | 1;

/// The three channels of a color, in their places.
pub fn spread(red: u32, green: u32, blue: u32) -> u64 {
    u64::from(red) << 40 | u64::from(green) << 20 | u64::from(blue)
}

pub fn parts(color: u64) -> (u32, u32, u32) {
    let part = |shift: u32| (color >> shift) as u32 & 0xF_FFFF;
    (part(40), part(20), part(0))
}

/// How often the averages run: a light blur needs fewer passes.
pub fn passes(blur: i32) -> usize {
    match blur {
        ..=4 => 1,
        5..=7 => 2,
        _ => 3,
    }
}

/// The box radius, in cells of 4 pixels, for a blur in pixels.
pub fn radius(blur: i32) -> usize {
    if blur <= 0 {
        0
    } else {
        ((blur.min(32) + 3) / 5).max(1) as usize
    }
}

/// The picture that is read.
pub struct Source<'a> {
    pub pixels: &'a [u32],
    pub stride: usize,
    pub screen: (i32, i32),
}

/// Makes the small picture: each cell is the average of 4x4 pixels, with 2 more
/// bits. Over the edge of the screen, the pixels at the edge count again.
pub fn shrink(source: &Source, grid: (i32, i32), columns: usize, small: &mut [u64]) {
    let (width, height) = (source.screen.0 as usize, source.screen.1 as usize);
    let (left, top) = (grid.0 as usize, grid.1 as usize);
    let full = (width.saturating_sub(left) / 4).min(columns);
    for (row, cells) in small.chunks_exact_mut(columns).enumerate() {
        let lines: [&[u32]; 4] = core::array::from_fn(|k| {
            let y = (top + row * 4 + k).min(height - 1);
            &source.pixels[y * source.stride..][..width]
        });
        for (column, cell) in cells.iter_mut().enumerate() {
            let x = left + column * 4;
            // Red and blue share one number, which is wide enough for 16.
            let (mut outer, mut green) = (0u32, 0u32);
            let mut add = |pixel: u32| {
                outer += pixel & 0x00FF_00FF;
                green += pixel & 0x0000_FF00;
            };
            if column < full {
                for line in lines {
                    line[x..x + 4].iter().for_each(|&pixel| add(pixel));
                }
            } else {
                for line in lines {
                    (0..4).for_each(|k| add(line[(x + k).min(width - 1)]));
                }
            }
            *cell = spread(outer >> 18, green >> 10, (outer & 0xFFFF) >> 2);
        }
    }
}

/// Divides all three channels by `count`, with a factor of 65536 / count.
fn average(sum: u64, factor: u32) -> u64 {
    let (red, green, blue) = parts(sum);
    let divide = |value: u32| (value * factor + 32768) >> 16;
    spread(divide(red), divide(green), divide(blue))
}

/// One pass along one row. Over the ends, the cells at the ends count again.
fn across(from: &[u64], to: &mut [u64], radius: usize, factor: u32) {
    let last = from.len() - 1;
    let mut sum = from[0] * radius as u64;
    for k in 0..=radius {
        sum += from[k.min(last)];
    }
    for (i, out) in to.iter_mut().enumerate() {
        *out = average(sum, factor);
        sum += from[(i + radius + 1).min(last)];
        sum -= from[i.saturating_sub(radius)];
    }
}

/// One pass down all columns at once, row by row, which the memory likes.
fn down(from: &[u64], to: &mut [u64], sums: &mut [u64], radius: usize, factor: u32) {
    let columns = sums.len();
    let last = from.len() / columns - 1;
    let row = |y: usize| &from[y.min(last) * columns..][..columns];
    for (sum, &first) in sums.iter_mut().zip(row(0)) {
        *sum = first * radius as u64;
    }
    for k in 0..=radius {
        sums.iter_mut().zip(row(k)).for_each(|(sum, &v)| *sum += v);
    }
    for (y, out) in to.chunks_exact_mut(columns).enumerate() {
        out.iter_mut()
            .zip(&*sums)
            .for_each(|(out, &sum)| *out = average(sum, factor));
        let (next, gone) = (row(y + radius + 1), row(y.saturating_sub(radius)));
        for ((sum, &next), &gone) in sums.iter_mut().zip(next).zip(gone) {
            *sum += next;
            *sum -= gone;
        }
    }
}

/// Some passes both ways. `spare` needs one row more than `small`.
pub fn soften(small: &mut [u64], spare: &mut [u64], columns: usize, radius: usize, passes: usize) {
    if radius == 0 {
        return;
    }
    let factor = (65536 + radius as u32) / (2 * radius as u32 + 1);
    let (other, sums) = spare.split_at_mut(small.len());
    for _ in 0..passes {
        for (from, to) in small
            .chunks_exact(columns)
            .zip(other.chunks_exact_mut(columns))
        {
            across(from, to, radius, factor);
        }
        down(other, small, &mut sums[..columns], radius, factor);
    }
}

/// Makes the colors one and a half times as strong.
pub fn saturate(small: &mut [u64]) {
    for cell in small {
        let (red, green, blue) = parts(*cell);
        let (red, green, blue) = (red as i32, green as i32, blue as i32);
        let gray = (54 * red + 183 * green + 19 * blue) >> 8;
        let stronger = |value: i32| (gray + (value - gray) * 3 / 2).clamp(0, 1023) as u32;
        *cell = spread(stronger(red), stronger(green), stronger(blue));
    }
}
