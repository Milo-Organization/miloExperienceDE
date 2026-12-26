//! Reads the lossless kind of WebP. This follows RFC 9649.

use super::transform::{self, Transform};
use crate::picture::filled;
use alloc::vec::Vec;

const DAMAGED: &str = "it is damaged";

/// Takes bits out of the data, the lowest ones first.
pub struct Bits<'a> {
    data: &'a [u8],
    /// In bits.
    place: usize,
}

impl Bits<'_> {
    /// At most 24 bits. After the end, all of them are zero.
    fn number(&mut self, count: usize) -> usize {
        let start = self.place / 8;
        let mut bytes = [0; 4];
        if let Some(rest) = self.data.get(start..) {
            let count = rest.len().min(4);
            bytes[..count].copy_from_slice(&rest[..count]);
        }
        let value = u32::from_le_bytes(bytes) >> (self.place % 8);
        self.place += count;
        value as usize & ((1 << count) - 1)
    }

    fn flag(&mut self) -> bool {
        self.number(1) != 0
    }

    fn check(&self) -> Result<(), &'static str> {
        if self.place > 8 * self.data.len() {
            return Err(DAMAGED);
        }
        Ok(())
    }
}

/// A code where frequent symbols are shorter.
struct Code {
    /// How many symbols there are of each length.
    counts: [u16; 16],
    /// All symbols, the shortest first.
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; 16];
        for &length in lengths {
            counts[usize::from(length)] += 1;
        }
        counts[0] = 0;
        let used: usize = counts.iter().map(|&count| usize::from(count)).sum();
        let mut symbols = Vec::new();
        symbols
            .try_reserve_exact(used)
            .map_err(|_| "not enough memory")?;
        for length in 1..16 {
            let same = lengths.iter().enumerate();
            let same = same.filter(|&(_, &one)| usize::from(one) == length);
            symbols.extend(same.map(|(symbol, _)| symbol as u16));
        }
        if used == 1 {
            // With only one, there is nothing to read.
            return Ok(Self { counts, symbols });
        }
        let mut left = 1i32;
        for &count in &counts[1..] {
            left = 2 * left - i32::from(count);
            if left < 0 {
                return Err(DAMAGED);
            }
        }
        if left != 0 {
            return Err(DAMAGED);
        }
        Ok(Self { counts, symbols })
    }

    fn read(&self, bits: &mut Bits) -> usize {
        if let [only] = self.symbols[..] {
            return only.into();
        }
        let next = bits.number(15);
        let (mut code, mut first, mut before) = (0, 0, 0);
        for length in 1..16 {
            code = 2 * code + (next >> (length - 1) & 1);
            first *= 2;
            let count = usize::from(self.counts[length]);
            if code < first + count {
                // Give back what was too much.
                bits.place -= 15 - length;
                return self.symbols[before + code - first].into();
            }
            before += count;
            first += count;
        }
        0
    }
}

fn read_code(bits: &mut Bits, size: usize, lengths: &mut Vec<u8>) -> Result<Code, &'static str> {
    const ORDER: [usize; 19] = [
        17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
    ];
    lengths.clear();
    lengths.resize(size, 0);
    if bits.flag() {
        // One or two symbols.
        let has_two = bits.flag();
        let width = if bits.flag() { 8 } else { 1 };
        let first = bits.number(width);
        *lengths.get_mut(first).ok_or(DAMAGED)? = 1;
        if has_two {
            let second = bits.number(8);
            *lengths.get_mut(second).ok_or(DAMAGED)? = 1;
        }
        return Code::new(lengths);
    }
    let count = 4 + bits.number(4);
    let mut small = [0; 19];
    for &place in &ORDER[..count] {
        small[place] = bits.number(3) as u8;
    }
    let code = Code::new(&small)?;
    let mut most = size;
    if bits.flag() {
        let width = 2 + 2 * bits.number(3);
        most = 2 + bits.number(width);
    }
    let mut before = 8;
    let mut place = 0;
    while place < size && most > 0 {
        bits.check()?;
        most -= 1;
        let (length, count) = match code.read(bits) {
            16 => (before, 3 + bits.number(2)),
            17 => (0, 3 + bits.number(3)),
            18 => (0, 11 + bits.number(7)),
            length => {
                if length > 0 {
                    before = length as u8;
                }
                (length as u8, 1)
            }
        };
        let same = lengths.get_mut(place..place + count).ok_or(DAMAGED)?;
        same.fill(length);
        place += count;
    }
    Code::new(lengths)
}

/// The colors that were there lately, at a place that depends on them.
struct Cache {
    colors: Vec<u32>,
    shift: u32,
}

impl Cache {
    fn add(&mut self, color: u32) {
        if !self.colors.is_empty() {
            let place = color.wrapping_mul(0x1E35_A7BD) >> self.shift;
            self.colors[place as usize] = color;
        }
    }
}

const LENGTHS: usize = 24;
/// How large the codes are, without the cache: green or a length, red, blue,
/// alpha, and how far back.
const SIZES: [usize; 5] = [256 + LENGTHS, 256, 256, 256, 40];

/// A length or a distance.
fn read_far(bits: &mut Bits, symbol: usize) -> usize {
    if symbol < 4 {
        return symbol + 1;
    }
    let extra = (symbol - 2) / 2;
    ((2 + symbol % 2) << extra) + bits.number(extra) + 1
}

/// Short distances mean pixels that are near in both directions. The numbers are
/// rows up times 16, and 8 minus columns to the left.
const NEAR: [u8; 120] = [
    24, 7, 23, 25, 40, 6, 39, 41, 22, 26, 38, 42, 56, 5, 55, 57, 21, 27, 54, 58, 37, 43, 72, 4, 71,
    73, 20, 28, 53, 59, 70, 74, 36, 44, 88, 69, 75, 52, 60, 3, 87, 89, 19, 29, 86, 90, 35, 45, 68,
    76, 85, 91, 51, 61, 104, 2, 103, 105, 18, 30, 102, 106, 34, 46, 84, 92, 67, 77, 101, 107, 50,
    62, 120, 1, 119, 121, 83, 93, 17, 31, 100, 108, 66, 78, 118, 122, 33, 47, 117, 123, 49, 63, 99,
    109, 82, 94, 0, 116, 124, 65, 79, 16, 32, 98, 110, 48, 115, 125, 81, 95, 64, 114, 126, 97, 111,
    80, 113, 127, 96, 112,
];

fn distance(symbol: usize, width: usize) -> usize {
    match NEAR.get(symbol - 1) {
        Some(&near) => {
            let (rows, columns) = (usize::from(near >> 4), usize::from(near & 15));
            (rows * width + 8).saturating_sub(columns).max(1)
        }
        None => symbol - NEAR.len(),
    }
}

/// Reads pixels. Only the picture itself can have several sets of codes, and not
/// the small pictures that say how to read it.
fn read_pixels(
    bits: &mut Bits,
    width: usize,
    height: usize,
    is_main: bool,
) -> Result<Vec<u32>, &'static str> {
    let mut cache = Cache {
        colors: Vec::new(),
        shift: 0,
    };
    if bits.flag() {
        let size = bits.number(4);
        if !(1..=11).contains(&size) {
            return Err(DAMAGED);
        }
        cache.colors = filled(0, 1 << size)?;
        cache.shift = 32 - size as u32;
    }
    let mut groups = None;
    let mut group_count = 1;
    if is_main && bits.flag() {
        let shift = 2 + bits.number(3);
        let columns = width.div_ceil(1 << shift);
        let map = read_pixels(bits, columns, height.div_ceil(1 << shift), false)?;
        let last = map.iter().map(|pixel| pixel >> 8 & 0xFFFF).max();
        group_count = last.unwrap_or(0) as usize + 1;
        groups = Some((map, shift, columns));
    }
    let mut codes: Vec<[Code; 5]> = Vec::new();
    let mut lengths = Vec::new();
    for _ in 0..group_count {
        bits.check()?;
        let mut read = |place: usize| {
            let more = if place == 0 { cache.colors.len() } else { 0 };
            read_code(bits, SIZES[place] + more, &mut lengths)
        };
        codes.push([read(0)?, read(1)?, read(2)?, read(3)?, read(4)?]);
    }

    let total = width * height;
    let mut pixels = filled(0u32, total)?;
    let mut place = 0;
    while place < total {
        bits.check()?;
        let group = groups.as_ref().map_or(0, |(map, shift, columns)| {
            let (x, y) = (place % width, place / width);
            (map[(y >> shift) * columns + (x >> shift)] >> 8 & 0xFFFF) as usize
        });
        let [green, red, blue, alpha, far] = &codes[group];
        let symbol = green.read(bits);
        if symbol < 256 {
            let red = red.read(bits);
            let blue = blue.read(bits);
            let alpha = alpha.read(bits);
            let color = (alpha << 24 | red << 16 | symbol << 8 | blue) as u32;
            pixels[place] = color;
            cache.add(color);
            place += 1;
        } else if symbol < 256 + LENGTHS {
            let length = read_far(bits, symbol - 256);
            let symbol = far.read(bits);
            let back = distance(read_far(bits, symbol), width);
            if back > place || length > total - place {
                return Err(DAMAGED);
            }
            for _ in 0..length {
                let color = pixels[place - back];
                pixels[place] = color;
                cache.add(color);
                place += 1;
            }
        } else {
            let known = cache.colors.get(symbol - 256 - LENGTHS);
            pixels[place] = *known.ok_or(DAMAGED)?;
            place += 1;
        }
    }
    bits.check()?;
    Ok(pixels)
}

/// The size, and whether some pixels are see-through.
pub fn size(data: &[u8]) -> Result<(usize, usize, bool), &'static str> {
    let start: &[u8; 5] = data.first_chunk().ok_or(DAMAGED)?;
    let mut bits = Bits {
        data: &start[1..],
        place: 0,
    };
    let (width, height) = (bits.number(14) + 1, bits.number(14) + 1);
    let has_alpha = bits.flag();
    if start[0] != 0x2F || bits.number(3) != 0 {
        return Err(DAMAGED);
    }
    Ok((width, height, has_alpha))
}

pub fn decode(data: &[u8]) -> Result<Vec<u32>, &'static str> {
    let (width, height, _) = size(data)?;
    decode_plain(&data[5..], width, height)
}

/// Reads pixels that have no size before them.
pub fn decode_plain(data: &[u8], width: usize, height: usize) -> Result<Vec<u32>, &'static str> {
    let mut bits = Bits { data, place: 0 };
    let mut transforms: Vec<Transform> = Vec::new();
    // Several pixels can be in one, if there are only a few colors.
    let mut packed = width;
    let mut used = [false; 4];
    while bits.flag() {
        let kind = bits.number(2);
        if core::mem::replace(&mut used[kind], true) {
            return Err(DAMAGED);
        }
        transforms.push(match kind {
            0 | 1 => {
                let shift = 2 + bits.number(3);
                let columns = packed.div_ceil(1 << shift);
                let rows = height.div_ceil(1 << shift);
                let blocks = read_pixels(&mut bits, columns, rows, false)?;
                let blocks = transform::Blocks {
                    pixels: blocks,
                    shift,
                    columns,
                };
                if kind == 0 {
                    Transform::Guess(blocks)
                } else {
                    Transform::Color(blocks)
                }
            }
            2 => Transform::Green,
            _ => {
                let count = 1 + bits.number(8);
                let mut colors = read_pixels(&mut bits, count, 1, false)?;
                for place in 1..count {
                    colors[place] = transform::add(colors[place], colors[place - 1]);
                }
                let shift = match count {
                    0..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                packed = width.div_ceil(1 << shift);
                Transform::Palette { colors, shift }
            }
        });
    }
    let mut pixels = read_pixels(&mut bits, packed, height, true)?;
    for transform in transforms.iter().rev() {
        if let Transform::Palette { .. } = transform {
            packed = width;
        }
        pixels = transform.undo(pixels, packed, height)?;
    }
    Ok(pixels)
}
