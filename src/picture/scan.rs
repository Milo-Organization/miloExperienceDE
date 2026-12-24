//! The blocks of one scan, in all the kinds that there are.

use super::huffman::{Bits, Table};

/// Where the numbers of a block go: the order goes in zigzags from the low to
/// the high frequencies.
pub const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Which numbers and which bits of them a scan brings.
#[derive(Clone, Copy)]
pub struct Band {
    pub start: usize,
    pub end: usize,
    /// Whether this scan only adds one more bit to what is there.
    pub is_refining: bool,
    /// The position of the lowest bit that this scan brings.
    pub low: u32,
}

fn limited(value: i32) -> i16 {
    value.clamp(-32768, 32767) as i16
}

/// A whole block of a sequential file.
pub fn whole(
    bits: &mut Bits,
    block: &mut [i16; 64],
    dc: &Table,
    ac: &Table,
    last: &mut i32,
) -> Option<()> {
    let size = bits.symbol(dc)?;
    *last = last
        .saturating_add(bits.signed(u32::from(size)))
        .clamp(-32768, 32767);
    block[0] = *last as i16;
    let mut k = 1;
    while k < 64 {
        let symbol = bits.symbol(ac)?;
        let (run, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if run != 15 {
                break;
            }
            k += 16;
            continue;
        }
        k += run;
        let value = bits.signed(size);
        if k > 63 {
            return None;
        }
        block[usize::from(ZIGZAG[k])] = limited(value);
        k += 1;
    }
    Some(())
}

/// The first number of a block in a progressive file.
pub fn first_number(
    bits: &mut Bits,
    block: &mut [i16; 64],
    dc: Option<&Table>,
    band: Band,
    last: &mut i32,
) -> Option<()> {
    if band.is_refining {
        if bits.take(1) != 0 {
            block[0] |= 1 << band.low;
        }
        return Some(());
    }
    // Only a first scan reads codes, so only it needs a table.
    let size = bits.symbol(dc?)?;
    *last = last
        .saturating_add(bits.signed(u32::from(size)))
        .clamp(-32768, 32767);
    block[0] = limited(*last << band.low);
    Some(())
}

/// The first bits of the other numbers. `run` counts blocks that have nothing
/// more in this band.
pub fn others_first(
    bits: &mut Bits,
    block: &mut [i16; 64],
    ac: &Table,
    band: Band,
    run: &mut u32,
) -> Option<()> {
    if *run > 0 {
        *run -= 1;
        return Some(());
    }
    let mut k = band.start;
    while k <= band.end {
        let symbol = bits.symbol(ac)?;
        let (skip, size) = (u32::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if skip != 15 {
                *run = (1 << skip) + bits.take(skip) - 1;
                break;
            }
            k += 16;
            continue;
        }
        k += skip as usize;
        let value = bits.signed(size);
        if k > band.end {
            return None;
        }
        block[usize::from(ZIGZAG[k])] = limited(value << band.low);
        k += 1;
    }
    Some(())
}

/// Adds the next bit to a number that is not zero.
fn correct(bits: &mut Bits, number: &mut i16, low: u32) {
    let bit = 1i16 << low;
    if bits.take(1) != 0 && *number & bit == 0 {
        *number = if *number > 0 {
            number.saturating_add(bit)
        } else {
            number.saturating_sub(bit)
        };
    }
}

/// One more bit for the other numbers.
pub fn others_again(
    bits: &mut Bits,
    block: &mut [i16; 64],
    ac: &Table,
    band: Band,
    run: &mut u32,
) -> Option<()> {
    let mut k = band.start;
    if *run == 0 {
        while k <= band.end {
            let symbol = bits.symbol(ac)?;
            let (mut skip, size) = (u32::from(symbol >> 4), symbol & 15);
            let mut new = 0;
            if size != 0 {
                new = if bits.take(1) != 0 {
                    1i16 << band.low
                } else {
                    -1i16 << band.low
                };
            } else if skip != 15 {
                *run = (1 << skip) + bits.take(skip);
                break;
            }
            // Skip `skip` zeros, and add a bit to every number on the way.
            while k <= band.end {
                let number = &mut block[usize::from(ZIGZAG[k])];
                if *number != 0 {
                    correct(bits, number, band.low);
                } else if skip == 0 {
                    break;
                } else {
                    skip -= 1;
                }
                k += 1;
            }
            if new != 0 && k <= band.end {
                block[usize::from(ZIGZAG[k])] = new;
            }
            k += 1;
        }
    }
    if *run > 0 {
        while k <= band.end {
            let number = &mut block[usize::from(ZIGZAG[k])];
            if *number != 0 {
                correct(bits, number, band.low);
            }
            k += 1;
        }
        *run -= 1;
    }
    Some(())
}
