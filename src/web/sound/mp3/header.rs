//! The header that every frame starts with, and what is where in the frame.

/// How many bytes a header has.
pub const SIZE: usize = 4;
/// No frame is larger than this.
pub const MOST: usize = 2881;

/// Thousands of bits per second, for MPEG-1 and for the later ones.
const SPEEDS: [[u32; 15]; 2] = [
    [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ],
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];
const RATES: [u32; 3] = [44_100, 48_000, 32_000];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Header {
    /// Samples per second.
    pub rate: u32,
    /// MPEG-1 has two halves in each frame. The later ones are for lower rates, and
    /// have just one.
    pub is_first: bool,
    /// Which of the lists of bands it uses.
    pub bands: usize,
    pub channels: usize,
    /// The channels are the sum and the difference of left and right.
    pub is_sum: bool,
    /// The upper part is there once, with a direction for each band.
    pub has_directions: bool,
    has_check: bool,
    /// The whole frame, in bytes.
    pub size: usize,
}

impl Header {
    pub fn read(data: &[u8]) -> Option<Self> {
        let &[first, second, third, fourth, ..] = data else {
            return None;
        };
        let version = second >> 3 & 3;
        // These bits are the same in every frame of layer III.
        if first != 0xFF || second >> 5 != 7 || second >> 1 & 3 != 1 || version == 1 {
            return None;
        }
        let is_first = version == 3;
        let speed = SPEEDS[usize::from(!is_first)].get(usize::from(third >> 4))?;
        let place = usize::from(third >> 2 & 3);
        let halvings = [2, 0, 1, 0][usize::from(version)];
        let rate = RATES.get(place)? >> halvings;
        if *speed == 0 {
            return None;
        }
        let whole = if is_first { 144_000 } else { 72_000 };
        let mode = fourth >> 6;
        let more = fourth >> 4 & 3;
        Some(Self {
            rate,
            is_first,
            bands: halvings * 3 + place,
            channels: if mode == 3 { 1 } else { 2 },
            is_sum: mode == 1 && more & 2 != 0,
            has_directions: mode == 1 && more & 1 != 0,
            has_check: second & 1 == 0,
            size: (whole * speed / rate) as usize + usize::from(third >> 1 & 1),
        })
    }

    /// Could both be from the same file?
    pub fn is_like(&self, other: &Self) -> bool {
        (self.rate, self.is_first) == (other.rate, other.is_first)
    }

    /// How many samples a frame has for each speaker.
    pub fn samples(&self) -> usize {
        if self.is_first { 1152 } else { 576 }
    }

    /// Where the description of the halves is, and how long.
    pub fn side(&self) -> (usize, usize) {
        let start = if self.has_check { SIZE + 2 } else { SIZE };
        let size = match (self.is_first, self.channels) {
            (true, 1) | (false, 2) => 17,
            (true, _) => 32,
            (false, _) => 9,
        };
        (start, size)
    }
}
