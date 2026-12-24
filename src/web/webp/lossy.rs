//! Reads the lossy kind of WebP, which is one picture of a VP8 video. This
//! follows RFC 6386.

use super::filter::{self, Strength};
use super::predict::{self, Mode, Plane};
use super::tables::{CHANCES, CHANGES, Chances, FIRST_STEPS, MODES, OTHER_STEPS};
use crate::picture::filled;
use alloc::vec::Vec;

const DAMAGED: &str = "it is damaged";

/// Takes bits that are not equally likely out of the data. After the end, all
/// of it is zero.
struct Bits<'a> {
    data: &'a [u8],
    place: usize,
    value: u64,
    /// How many bits of `value` are there.
    count: u32,
    range: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            place: 0,
            value: 0,
            count: 0,
            range: 255,
        }
    }

    /// `chance` is how likely a zero is, of 256.
    fn bit(&mut self, chance: u8) -> bool {
        while self.count < 16 {
            let next = self.data.get(self.place).copied().unwrap_or(0);
            self.value = self.value << 8 | u64::from(next);
            self.place += 1;
            self.count += 8;
        }
        let split = 1 + (((self.range - 1) * u32::from(chance)) >> 8);
        let limit = u64::from(split) << (self.count - 8);
        let is_set = self.value >= limit;
        if is_set {
            self.value -= limit;
            self.range -= split;
        } else {
            self.range = split;
        }
        let shift = self.range.leading_zeros() - 24;
        self.range <<= shift;
        self.count -= shift;
        is_set
    }

    fn flag(&mut self) -> bool {
        self.bit(128)
    }

    fn number(&mut self, bits: u32) -> i32 {
        (0..bits).fold(0, |number, _| number << 1 | i32::from(self.flag()))
    }

    fn signed(&mut self, bits: u32) -> i32 {
        let number = self.number(bits);
        if self.flag() { -number } else { number }
    }

    /// A signed number, or zero if it is not there.
    fn maybe(&mut self, bits: u32) -> i32 {
        if self.flag() { self.signed(bits) } else { 0 }
    }
}

/// Parts of a picture can have settings of their own.
#[derive(Default)]
struct Segments {
    is_on: bool,
    has_map: bool,
    is_absolute: bool,
    quality: [i32; 4],
    filter: [i32; 4],
    chances: [u8; 3],
}

/// How large one step is: the first coefficient, and the others.
#[derive(Clone, Copy, Default)]
struct Steps {
    luma: [i32; 2],
    /// For the averages of all blocks in a macroblock.
    second: [i32; 2],
    color: [i32; 2],
}

struct Header {
    segments: Segments,
    is_simple: bool,
    level: i32,
    sharpness: i32,
    /// How much this changes for all squares, and for those with small blocks.
    level_changes: Option<(i32, i32)>,
    steps: [Steps; 4],
    chances: Chances,
    /// How likely squares without coefficients are, if there are some.
    skip: Option<u8>,
}

pub struct Planes {
    pub width: usize,
    pub height: usize,
    pub luma: Plane,
    pub blue: Plane,
    pub red: Plane,
}

/// The size is in the first bytes.
pub fn size(data: &[u8]) -> Result<(usize, usize), &'static str> {
    let start: &[u8; 10] = data.first_chunk().ok_or(DAMAGED)?;
    // Only whole pictures work, and not changes to the one before.
    if start[0] & 1 != 0 || start[3..6] != [0x9D, 0x01, 0x2A] {
        return Err(DAMAGED);
    }
    let number = |at| usize::from(u16::from_le_bytes([start[at], start[at + 1]]) & 0x3FFF);
    Ok((number(6), number(8)))
}

fn read_header(bits: &mut Bits) -> (Header, usize) {
    // The kind of color, and whether numbers can be too large. We always check.
    bits.number(2);
    let mut segments = Segments {
        chances: [255; 3],
        ..Segments::default()
    };
    segments.is_on = bits.flag();
    if segments.is_on {
        segments.has_map = bits.flag();
        if bits.flag() {
            segments.is_absolute = bits.flag();
            segments.quality = core::array::from_fn(|_| bits.maybe(7));
            segments.filter = core::array::from_fn(|_| bits.maybe(6));
        }
        if segments.has_map {
            for chance in &mut segments.chances {
                if bits.flag() {
                    *chance = bits.number(8) as u8;
                }
            }
        }
    }
    let is_simple = bits.flag();
    let level = bits.number(6);
    let sharpness = bits.number(3);
    let level_changes = bits.flag().then(|| {
        let mut changes = [0; 8];
        if bits.flag() {
            changes = core::array::from_fn(|_| bits.maybe(6));
        }
        (changes[0], changes[4])
    });
    let parts = 1 << bits.number(2);
    let quality = bits.number(7);
    let changes: [i32; 5] = core::array::from_fn(|_| bits.maybe(4));
    let steps = core::array::from_fn(|segment| {
        let quality = match (segments.is_on, segments.is_absolute) {
            (false, _) => quality,
            (true, true) => segments.quality[segment],
            (true, false) => quality + segments.quality[segment],
        };
        let place = |change: i32, most| (quality + change).clamp(0, most) as usize;
        let first = |change, most| i32::from(FIRST_STEPS[place(change, most)]);
        let other = |change| i32::from(OTHER_STEPS[place(change, 127)]);
        Steps {
            luma: [first(changes[0], 127), other(0)],
            second: [
                first(changes[1], 127) * 2,
                (other(changes[2]) * 155 / 100).max(8),
            ],
            color: [first(changes[3], 117), other(changes[4])],
        }
    });
    // Whether to keep the chances for the next picture of a video.
    bits.flag();
    let mut chances = CHANCES;
    let old = chances.as_flattened_mut().as_flattened_mut();
    let new = CHANGES.as_flattened().as_flattened();
    for (old, new) in old.iter_mut().flatten().zip(new.iter().flatten()) {
        if bits.bit(*new) {
            *old = bits.number(8) as u8;
        }
    }
    let skip = bits.flag().then(|| bits.number(8) as u8);
    let header = Header {
        segments,
        is_simple,
        level,
        sharpness,
        level_changes,
        steps,
        chances,
        skip,
    };
    (header, parts)
}

impl Header {
    fn strength(&self, segment: usize, has_small: bool) -> Strength {
        let mut level = match (self.segments.is_on, self.segments.is_absolute) {
            (false, _) => self.level,
            (true, true) => self.segments.filter[segment],
            (true, false) => self.level + self.segments.filter[segment],
        };
        if let Some((all, small)) = self.level_changes {
            level += all + if has_small { small } else { 0 };
        }
        Strength::new(level.clamp(0, 63), self.sharpness)
    }
}

/// The order of the coefficients, from coarse to fine.
const ORDER: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
/// Which chances are for which coefficient. The last one is never used.
const BANDS: [usize; 17] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7, 0];

/// Reads the size of a coefficient that is larger than one.
fn large(bits: &mut Bits, chances: &[u8; 11]) -> i32 {
    const MORE: [&[u8]; 4] = [
        &[173, 148, 140],
        &[176, 155, 140, 135],
        &[180, 157, 141, 134, 130],
        &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129],
    ];
    if !bits.bit(chances[3]) {
        return if !bits.bit(chances[4]) {
            2
        } else {
            3 + i32::from(bits.bit(chances[5]))
        };
    }
    if !bits.bit(chances[6]) {
        return if !bits.bit(chances[7]) {
            5 + i32::from(bits.bit(159))
        } else {
            let high = i32::from(bits.bit(165));
            7 + 2 * high + i32::from(bits.bit(145))
        };
    }
    let high = usize::from(bits.bit(chances[8]));
    let group = 2 * high + usize::from(bits.bit(chances[9 + high]));
    let more = MORE[group].iter();
    let extra = more.fold(0, |extra, &chance| extra << 1 | i32::from(bits.bit(chance)));
    3 + (8 << group) + extra
}

/// Reads the coefficients of a block from `first` on. Returns the place after the
/// last one.
fn read_block(
    bits: &mut Bits,
    chances: &[[[u8; 11]; 3]; 8],
    before: usize,
    steps: [i32; 2],
    first: usize,
    block: &mut [i32; 16],
) -> usize {
    let mut place = first;
    let mut now = &chances[BANDS[place]][before];
    while place < 16 {
        if !bits.bit(now[0]) {
            return place;
        }
        while !bits.bit(now[1]) {
            place += 1;
            if place == 16 {
                return 16;
            }
            now = &chances[BANDS[place]][0];
        }
        let next = &chances[BANDS[place + 1]];
        let value = if bits.bit(now[2]) {
            let value = large(bits, now);
            now = &next[2];
            value
        } else {
            now = &next[1];
            1
        };
        let value = if bits.flag() { -value } else { value };
        block[ORDER[place]] = value * steps[usize::from(place > 0)];
        place += 1;
    }
    16
}

/// Whether the blocks above or to the left had coefficients.
#[derive(Clone, Copy, Default)]
struct Before {
    luma: [bool; 4],
    blue: [bool; 2],
    red: [bool; 2],
    second: bool,
}

/// All blocks of a macroblock: 16 for the brightness, then 4 and 4 for the
/// colors.
type Blocks = [[i32; 16]; 24];

/// Reads everything for a macroblock. Returns whether it changes anything.
fn read_blocks(
    bits: &mut Bits,
    chances: &Chances,
    steps: &Steps,
    has_small: bool,
    (top, left): (&mut Before, &mut Before),
    blocks: &mut Blocks,
) -> bool {
    let mut is_changed = false;
    let (kind, first) = if has_small { (3, 0) } else { (0, 1) };
    if !has_small {
        let mut second = [0; 16];
        let before = usize::from(top.second) + usize::from(left.second);
        let end = read_block(bits, &chances[1], before, steps.second, 0, &mut second);
        (top.second, left.second) = (end > 0, end > 0);
        let averages = predict::spread(&second);
        for (block, average) in blocks.iter_mut().zip(averages) {
            block[0] = average;
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let before = usize::from(top.luma[x]) + usize::from(left.luma[y]);
            let block = &mut blocks[4 * y + x];
            let end = read_block(bits, &chances[kind], before, steps.luma, first, block);
            (top.luma[x], left.luma[y]) = (end > first, end > first);
            is_changed |= end > 1 || block[0] != 0;
        }
    }
    let (blue, red) = blocks[16..].split_at_mut(4);
    let colors = [
        (blue, &mut top.blue, &mut left.blue),
        (red, &mut top.red, &mut left.red),
    ];
    for (blocks, top, left) in colors {
        for (place, block) in blocks.iter_mut().enumerate() {
            let (x, y) = (place % 2, place / 2);
            let before = usize::from(top[x]) + usize::from(left[y]);
            let end = read_block(bits, &chances[2], before, steps.color, 0, block);
            (top[x], left[y]) = (end > 0, end > 0);
            is_changed |= end > 0;
        }
    }
    is_changed
}

/// How the brightness of a macroblock is predicted.
enum Luma {
    Whole(Mode),
    /// Numbers for `predict::small`.
    Small([u8; 16]),
}

fn read_luma(bits: &mut Bits, top: &mut [u8], left: &mut [u8; 4]) -> Luma {
    if bits.bit(145) {
        let mode = match bits.bit(156) {
            true if bits.bit(128) => Mode::Slope,
            true => Mode::Left,
            false if bits.bit(163) => Mode::Top,
            false => Mode::Average,
        };
        // For the small blocks next to it, it counts as one of theirs.
        let like = match mode {
            Mode::Average => predict::AVERAGE,
            Mode::Slope => predict::SLOPE,
            Mode::Top => predict::TOP,
            Mode::Left => predict::LEFT,
        };
        top.fill(like);
        left.fill(like);
        return Luma::Whole(mode);
    }
    let mut modes = [0; 16];
    for (place, mode) in modes.iter_mut().enumerate() {
        let (x, y) = (place % 4, place / 4);
        let chances = &MODES[usize::from(top[x])][usize::from(left[y])];
        // Each step leaves out one more of them.
        *mode = if !bits.bit(chances[0]) {
            predict::AVERAGE
        } else if !bits.bit(chances[1]) {
            predict::SLOPE
        } else if !bits.bit(chances[2]) {
            predict::TOP
        } else if !bits.bit(chances[3]) {
            if !bits.bit(chances[4]) {
                predict::LEFT
            } else {
                4 + u8::from(bits.bit(chances[5]))
            }
        } else if !bits.bit(chances[6]) {
            6
        } else if !bits.bit(chances[7]) {
            7
        } else {
            8 + u8::from(bits.bit(chances[8]))
        };
        (top[x], left[y]) = (*mode, *mode);
    }
    Luma::Small(modes)
}

fn read_color(bits: &mut Bits) -> Mode {
    if !bits.bit(142) {
        Mode::Average
    } else if !bits.bit(114) {
        Mode::Top
    } else if bits.bit(183) {
        Mode::Slope
    } else {
        Mode::Left
    }
}

pub fn decode(data: &[u8]) -> Result<Planes, &'static str> {
    let (width, height) = size(data)?;
    if width == 0 || height == 0 {
        return Err(DAMAGED);
    }
    let tag = u32::from_le_bytes([data[0], data[1], data[2], 0]);
    let (first, rest) = data[10..]
        .split_at_checked((tag >> 5) as usize)
        .ok_or(DAMAGED)?;
    let mut bits = Bits::new(first);
    let (header, count) = read_header(&mut bits);

    // The rows take turns with the parts that have the coefficients.
    let (sizes, mut rest) = rest.split_at_checked(3 * (count - 1)).ok_or(DAMAGED)?;
    let mut parts = Vec::with_capacity(count);
    for &[a, b, c] in sizes.as_chunks().0 {
        let size = u32::from_le_bytes([a, b, c, 0]) as usize;
        let (part, after) = rest.split_at(size.min(rest.len()));
        parts.push(Bits::new(part));
        rest = after;
    }
    parts.push(Bits::new(rest));

    let (columns, rows) = (width.div_ceil(16), height.div_ceil(16));
    let mut planes = Planes {
        width,
        height,
        luma: Plane::new(16 * columns, 16 * rows)?,
        blue: Plane::new(8 * columns, 8 * rows)?,
        red: Plane::new(8 * columns, 8 * rows)?,
    };
    let mut strengths = filled(Strength::default(), columns * rows)?;
    let mut top_modes = filled(predict::AVERAGE, 4 * columns)?;
    let mut top = filled(Before::default(), columns)?;
    for row in 0..rows {
        let part = &mut parts[row % count];
        let mut left_modes = [predict::AVERAGE; 4];
        let mut left = Before::default();
        for column in 0..columns {
            let mut segment = 0;
            if header.segments.has_map {
                let chances = &header.segments.chances;
                let high = bits.bit(chances[0]);
                segment = 2 * u8::from(high) + u8::from(bits.bit(chances[1 + usize::from(high)]));
            }
            let is_empty = header.skip.is_some_and(|chance| bits.bit(chance));
            let modes = &mut top_modes[4 * column..4 * column + 4];
            let luma = read_luma(&mut bits, modes, &mut left_modes);
            let color = read_color(&mut bits);

            let has_small = matches!(luma, Luma::Small(_));
            let mut blocks: Blocks = [[0; 16]; 24];
            let top = &mut top[column];
            let steps = &header.steps[usize::from(segment)];
            let is_changed = if is_empty {
                for before in [&mut *top, &mut left] {
                    // The averages are only there without small blocks, so with
                    // them, what was before still counts.
                    let second = before.second && has_small;
                    *before = Before {
                        second,
                        ..Before::default()
                    };
                }
                false
            } else {
                let before = (&mut *top, &mut left);
                read_blocks(part, &header.chances, steps, has_small, before, &mut blocks)
            };
            let mut strength = header.strength(segment.into(), has_small);
            strength.has_inner = has_small || is_changed;
            strengths[row * columns + column] = strength;

            let (x, y) = (16 * column, 16 * row);
            match luma {
                Luma::Whole(mode) => {
                    planes.luma.predict(x, y, 16, mode);
                    for (place, block) in blocks[..16].iter().enumerate() {
                        planes.luma.add(x + place % 4 * 4, y + place / 4 * 4, block);
                    }
                }
                Luma::Small(modes) => {
                    let right = planes.luma.above_right(x, y);
                    for (place, (mode, block)) in modes.iter().zip(&blocks).enumerate() {
                        let (x, y) = (x + place % 4 * 4, y + place / 4 * 4);
                        // What is to the right of the square is not there yet, so
                        // all rows take it from above the square.
                        let right = (place % 4 == 3).then_some(right);
                        planes.luma.predict_small(x, y, *mode, right);
                        planes.luma.add(x, y, block);
                    }
                }
            }
            let colors = [&mut planes.blue, &mut planes.red];
            for (plane, blocks) in colors.into_iter().zip(blocks[16..].as_chunks::<4>().0) {
                let (x, y) = (8 * column, 8 * row);
                plane.predict(x, y, 8, color);
                for (place, block) in blocks.iter().enumerate() {
                    plane.add(x + place % 2 * 4, y + place / 2 * 4, block);
                }
            }
        }
    }
    if header.level > 0 {
        for (place, strength) in strengths.iter().enumerate() {
            let (x, y) = (place % columns, place / columns);
            filter::smooth(&mut planes, x, y, strength, header.is_simple);
        }
    }
    Ok(planes)
}
