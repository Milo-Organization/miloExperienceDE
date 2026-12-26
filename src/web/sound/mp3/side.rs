//! What a frame says about its halves, before their values.

use super::bands::Bands;
use super::header::Header;
use crate::sound::bits::Bits;

/// How the values of a half turn into sound over time.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Long,
    /// Goes from long to short.
    Start,
    /// Three short ones after each other, for sudden sounds.
    Short,
    /// Goes back from short to long.
    Stop,
}

/// One channel of one half.
#[derive(Clone, Copy, Default)]
pub struct Half {
    /// How many bits it has.
    pub length: usize,
    /// How many of the first lines are in pairs.
    pub paired: usize,
    pub gain: i32,
    /// How the factors are stored.
    pub storage: usize,
    pub shape: Shape,
    /// The lowest lines are long, even if the others are short.
    pub is_mixed: bool,
    /// The table for each part of the pairs.
    pub tables: [usize; 3],
    /// Where the first two parts end.
    pub ends: [usize; 2],
    pub quieter: [i32; 3],
    /// High bands get a bit more than their factors say.
    pub has_extra: bool,
    pub has_large_steps: bool,
    pub has_plain_fours: bool,
}

/// All of a frame.
#[derive(Default)]
pub struct Side {
    /// How many bytes before this frame its values start.
    pub before: usize,
    /// Which factors of the second half are those of the first, for each channel.
    pub shares: [usize; 2],
    pub halves: [[Half; 2]; 2],
}

impl Side {
    pub fn read(data: &[u8], header: &Header, bands: &Bands) -> Self {
        let bits = &mut Bits::new(data);
        let mut side = Self::default();
        let channels = header.channels;
        if header.is_first {
            side.before = bits.take(9);
            bits.take(if channels == 1 { 5 } else { 3 });
            for share in &mut side.shares[..channels] {
                *share = bits.take(4);
            }
        } else {
            side.before = bits.take(8);
            bits.take(channels);
        }
        let count = if header.is_first { 2 } else { 1 };
        for half in &mut side.halves[..count] {
            for channel in &mut half[..channels] {
                *channel = Half::read(bits, header, bands);
            }
        }
        side
    }
}

impl Half {
    fn read(bits: &mut Bits, header: &Header, bands: &Bands) -> Self {
        let mut half = Self {
            length: bits.take(12),
            paired: (bits.take(9) * 2).min(576),
            gain: bits.take(8) as i32,
            storage: bits.take(if header.is_first { 4 } else { 9 }),
            ..Self::default()
        };
        if bits.is_set() {
            half.shape = [Shape::Long, Shape::Start, Shape::Short, Shape::Stop][bits.take(2)];
            half.is_mixed = bits.is_set() && half.shape == Shape::Short;
            half.tables = [bits.take(5), bits.take(5), 0];
            half.quieter = [(); 3].map(|()| bits.take(3) as i32);
            let first = match half.shape {
                Shape::Short => bands.short[3] * 3,
                _ => bands.long[8],
            };
            half.ends = [first, 576];
        } else {
            half.tables = [(); 3].map(|()| bits.take(5));
            let first = bits.take(4) + 1;
            let second = first + bits.take(3) + 1;
            half.ends = [bands.long[first], bands.long[second.min(22)]];
        }
        half.has_extra = header.is_first && bits.is_set();
        half.has_large_steps = bits.is_set();
        half.has_plain_fours = bits.is_set();
        half
    }
}
