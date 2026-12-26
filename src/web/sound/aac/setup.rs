//! What a file says once for all frames.

use super::tables::RATES;
use crate::sound::bits::Bits;

pub struct Setup {
    pub rate: u32,
    /// The number of the rate, or of the next one that is lower.
    pub kind: usize,
}

impl Setup {
    pub fn read(data: &[u8]) -> Result<Self, &'static str> {
        let mut bits = Bits::new(data);
        let mut kind = read_kind(&mut bits);
        let (mut rate, mut number) = read_rate(&mut bits);
        bits.take(4);
        if matches!(kind, 5 | 29) {
            // The upper half of the frequencies comes in another way. This is about the
            // lower half.
            let _ = read_rate(&mut bits);
            kind = read_kind(&mut bits);
        }
        if kind != 2 {
            return Err("it is an uncommon kind of AAC");
        }
        if bits.is_set() {
            return Err("its frames have an uncommon length");
        }
        if !(7000..=96_000).contains(&rate) {
            (rate, number) = (48_000, 3);
        }
        Ok(Self { rate, kind: number })
    }
}

fn read_kind(bits: &mut Bits) -> usize {
    match bits.take(5) {
        31 => 32 + bits.take(6),
        kind => kind,
    }
}

/// The rate, and its number.
fn read_rate(bits: &mut Bits) -> (u32, usize) {
    match bits.take(4) {
        15 => {
            let rate = bits.take(24) as u32;
            // The one that is closest has the right tables.
            let numbers = 0..RATES.len();
            let closest = numbers.min_by_key(|&number| RATES[number].abs_diff(rate));
            (rate, closest.unwrap_or(0))
        }
        number => (RATES.get(number).copied().unwrap_or(0), number.min(12)),
    }
}

/// Skips a list of which channels there are, and for what.
pub fn skip_channels(bits: &mut Bits) {
    bits.take(10);
    let [front, side, back] = [0; 3].map(|_| bits.take(4));
    let (deep, data, shared) = (bits.take(2), bits.take(3), bits.take(4));
    for size in [4, 4, 3] {
        if bits.is_set() {
            bits.take(size);
        }
    }
    bits.place += (front + side + back + shared) * 5 + (deep + data) * 4;
    bits.align();
    let comment = bits.take(8);
    bits.place += comment * 8;
}
