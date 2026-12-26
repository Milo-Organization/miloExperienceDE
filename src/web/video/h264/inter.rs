//! Copies blocks from other pictures, also from between their pixels.

use super::frame::Plane;
use super::header::Weight;

/// Blocks are up to this wide and high.
pub const MOST: usize = 16;
/// Around a block, this many pixels more count for places between pixels.
const MORE: usize = 5;
const ROOM: usize = (MOST + MORE) * (MOST + MORE);

/// Where a block is from: a place in whole pixels, and the size.
#[derive(Clone, Copy)]
struct Part {
    x: i32,
    y: i32,
    width: usize,
    height: usize,
}

/// Finds a part of a picture. Pixels outside are like those at the edge.
fn cut<'a>(plane: &'a Plane, part: Part, room: &'a mut [u8; ROOM]) -> (&'a [u8], usize) {
    let (width, height) = (plane.width as i32, plane.height as i32);
    let is_inside = part.x >= 0
        && part.y >= 0
        && part.x + part.width as i32 <= width
        && part.y + part.height as i32 <= height;
    if is_inside {
        let start = part.y as usize * plane.width + part.x as usize;
        return (&plane.data[start..], plane.width);
    }
    for (row, y) in room.chunks_mut(MOST + MORE).take(part.height).zip(part.y..) {
        let line = &plane.data[y.clamp(0, height - 1) as usize * plane.width..][..plane.width];
        for (pixel, x) in row[..part.width].iter_mut().zip(part.x..) {
            *pixel = line[x.clamp(0, width - 1) as usize];
        }
    }
    (&room[..], MOST + MORE)
}

/// Six pixels in a row say what is between the two in the middle.
fn six(pixels: [i32; 6]) -> i32 {
    pixels[0] + pixels[5] - 5 * (pixels[1] + pixels[4]) + 20 * (pixels[2] + pixels[3])
}

fn round(value: i32) -> u8 {
    ((value + 16) >> 5).clamp(0, 255) as u8
}

/// A block that is on its way.
type Block = [u8; MOST * MOST];

/// Between pixels that are next to each other.
fn across(from: &[u8], stride: usize, out: &mut [u8], out_stride: usize, size: (usize, usize)) {
    let rows = out.chunks_mut(out_stride).zip(from.chunks(stride));
    for (out, row) in rows.take(size.1) {
        let row = &row[..size.0 + MORE];
        for (pixel, near) in out.iter_mut().zip(row.array_windows::<6>()) {
            *pixel = round(six(near.map(i32::from)));
        }
    }
}

/// Between pixels that are above each other.
fn down(from: &[u8], stride: usize, out: &mut [u8], out_stride: usize, size: (usize, usize)) {
    for (y, out) in out.chunks_mut(out_stride).take(size.1).enumerate() {
        let rows: [&[u8]; 6] = core::array::from_fn(|row| &from[(y + row) * stride..][..size.0]);
        for (x, pixel) in out[..size.0].iter_mut().enumerate() {
            *pixel = round(six(rows.map(|row| i32::from(row[x]))));
        }
    }
}

/// Between four pixels.
fn middle(from: &[u8], stride: usize, out: &mut [u8], out_stride: usize, size: (usize, usize)) {
    let mut lines = [[0i16; MOST]; MOST + MORE];
    for (line, row) in lines
        .iter_mut()
        .zip(from.chunks(stride))
        .take(size.1 + MORE)
    {
        let row = &row[..size.0 + MORE];
        for (value, near) in line.iter_mut().zip(row.array_windows::<6>()) {
            *value = six(near.map(i32::from)) as i16;
        }
    }
    for (out, lines) in out
        .chunks_mut(out_stride)
        .zip(lines.array_windows::<6>())
        .take(size.1)
    {
        for (x, pixel) in out[..size.0].iter_mut().enumerate() {
            let value = six([0, 1, 2, 3, 4, 5].map(|row: usize| i32::from(lines[row][x])));
            *pixel = ((value + 512) >> 10).clamp(0, 255) as u8;
        }
    }
}

/// Makes a block the average of itself and another one.
fn join(out: &mut [u8], out_stride: usize, other: &[u8], stride: usize, size: (usize, usize)) {
    let rows = out.chunks_mut(out_stride).zip(other.chunks(stride));
    for (out, other) in rows.take(size.1) {
        let out = out[..size.0].as_chunks_mut::<4>().0;
        for (out, other) in out.iter_mut().zip(other[..size.0].as_chunks::<4>().0) {
            // Four pixels at once.
            let (one, two) = (u32::from_ne_bytes(*out), u32::from_ne_bytes(*other));
            let average = (one | two) - (((one ^ two) >> 1) & 0x7F7F_7F7F);
            *out = average.to_ne_bytes();
        }
    }
}

/// Copies a block of the light. The place is in quarters of a pixel.
pub fn light(
    plane: &Plane,
    (x, y): (i32, i32),
    out: &mut [u8],
    out_stride: usize,
    size: (usize, usize),
) {
    let mut room = [0; ROOM];
    let (left, top) = (x & 3, y & 3);
    let (width, height) = size;
    if left == 0 && top == 0 {
        let part = Part {
            x: x >> 2,
            y: y >> 2,
            width,
            height,
        };
        let (from, stride) = cut(plane, part, &mut room);
        for (out, row) in out
            .chunks_mut(out_stride)
            .zip(from.chunks(stride))
            .take(height)
        {
            out[..width].copy_from_slice(&row[..width]);
        }
        return;
    }
    let part = Part {
        x: (x >> 2) - 2,
        y: (y >> 2) - 2,
        width: width + MORE,
        height: height + MORE,
    };
    let (from, stride) = cut(plane, part, &mut room);
    // The pixel that the place is right after.
    let whole = 2 * stride + 2;
    let mut other: Block = [0; MOST * MOST];
    // The closest row and column with half places.
    let row = &from[(2 + (top as usize) / 2) * stride..];
    let column = &from[2 + (left as usize) / 2..];
    let row_exact = &from[2 * stride..];
    match (left, top) {
        (2, 2) => middle(from, stride, out, out_stride, size),
        (_, 0) => {
            across(row_exact, stride, out, out_stride, size);
            if left != 2 {
                let near = &from[whole + left as usize / 2..];
                join(out, out_stride, near, stride, size);
            }
        }
        (0, _) => {
            down(&from[2..], stride, out, out_stride, size);
            if top != 2 {
                let near = &from[whole + top as usize / 2 * stride..];
                join(out, out_stride, near, stride, size);
            }
        }
        (2, _) => {
            middle(from, stride, out, out_stride, size);
            across(row, stride, &mut other, MOST, size);
            join(out, out_stride, &other, MOST, size);
        }
        (_, 2) => {
            middle(from, stride, out, out_stride, size);
            down(column, stride, &mut other, MOST, size);
            join(out, out_stride, &other, MOST, size);
        }
        _ => {
            across(row, stride, out, out_stride, size);
            down(column, stride, &mut other, MOST, size);
            join(out, out_stride, &other, MOST, size);
        }
    }
}

/// Copies a block of a color. The place is in eighths of a pixel.
pub fn color(
    plane: &Plane,
    (x, y): (i32, i32),
    out: &mut [u8],
    out_stride: usize,
    size: (usize, usize),
) {
    let mut room = [0; ROOM];
    let (left, top) = ((x & 7) as u32, (y & 7) as u32);
    let part = Part {
        x: x >> 3,
        y: y >> 3,
        width: size.0 + 1,
        height: size.1 + 1,
    };
    let (from, stride) = cut(plane, part, &mut room);
    let weights = [
        (8 - left) * (8 - top),
        left * (8 - top),
        (8 - left) * top,
        left * top,
    ];
    for (y, out) in out.chunks_mut(out_stride).take(size.1).enumerate() {
        let one = &from[y * stride..][..=size.0];
        let two = &from[(y + 1) * stride..][..=size.0];
        let near = one.array_windows::<2>().zip(two.array_windows::<2>());
        for (pixel, (one, two)) in out.iter_mut().zip(near) {
            let sum = weights[0] * u32::from(one[0])
                + weights[1] * u32::from(one[1])
                + weights[2] * u32::from(two[0])
                + weights[3] * u32::from(two[1]);
            *pixel = ((sum + 32) >> 6) as u8;
        }
    }
}

/// Makes a block brighter or darker.
pub fn weigh(
    out: &mut [u8],
    stride: usize,
    size: (usize, usize),
    shift: u32,
    (factor, more): Weight,
) {
    if (factor, more) == (1 << shift, 0) {
        return;
    }
    let half = if shift > 0 { 1 << (shift - 1) } else { 0 };
    for row in out.chunks_mut(stride).take(size.1) {
        for pixel in &mut row[..size.0] {
            let value = ((i32::from(*pixel) * factor + half) >> shift) + more;
            *pixel = value.clamp(0, 255) as u8;
        }
    }
}

/// Joins two blocks. Without weights, both count the same.
pub fn blend(
    out: &mut [u8],
    stride: usize,
    other: &[u8],
    size: (usize, usize),
    weights: Option<(u32, Weight, Weight)>,
) {
    let Some((shift, one, two)) = weights else {
        if size.0 >= 4 {
            return join(out, stride, other, MOST, size);
        }
        return blend(out, stride, other, size, Some((0, (1, 0), (1, 0))));
    };
    let more = (one.1 + two.1 + 1) >> 1;
    for (out, other) in out.chunks_mut(stride).zip(other.chunks(MOST)).take(size.1) {
        for (pixel, &other) in out[..size.0].iter_mut().zip(other) {
            let sum = i32::from(*pixel) * one.0 + i32::from(other) * two.0;
            let value = ((sum + (1 << shift)) >> (shift + 1)) + more;
            *pixel = value.clamp(0, 255) as u8;
        }
    }
}
