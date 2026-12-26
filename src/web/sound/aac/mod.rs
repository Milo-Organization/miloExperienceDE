//! Decodes AAC, which most videos have for their sound. This is the common kind, which is
//! called LC. Of the kinds for very slow connections, it plays the lower half of the
//! frequencies.
//!
//! A frame has 1024 lines for every channel, which say how much there is of each frequency:
//!
//! - `setup` is what a file says once for all frames.
//! - `side` says how the lines of a frame are stored, and `lines` reads them.
//! - `pair` makes left and right from what they have in common.
//! - `shape` hides noise where the sound is loud.
//! - `time` turns the lines into samples.

mod lines;
mod pair;
pub mod setup;
mod shape;
mod side;
mod tables;
mod time;

use super::Sample;
use super::bits::Bits;
use alloc::vec::Vec;
use lines::{LINES, Lines, Reader};
use setup::Setup;
use side::{Frame, Side};
use time::{Rest, Turner};

/// How many samples a frame has.
pub const SAMPLES: usize = LINES;
/// Most channels that a frame can have here.
const MOST: usize = 8;

/// Where a channel can be heard.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Left,
    Right,
    Middle,
    /// Only for speakers that nobody has here.
    Nowhere,
}

pub struct Decoder {
    pub setup: Setup,
    reader: Reader,
    turner: Turner,
    /// What each channel needs from the frame before.
    rests: Vec<Rest>,
}

/// One channel of a frame, which is ready to be heard.
struct Channel {
    place: Place,
    is_first: bool,
    samples: Vec<i32>,
}

impl Decoder {
    /// `setup` is what the file says before the first frame.
    pub fn new(setup: &[u8]) -> Result<Self, &'static str> {
        Ok(Self {
            setup: Setup::read(setup)?,
            reader: Reader::new(),
            turner: Turner::new(),
            rests: Vec::new(),
        })
    }

    /// The next frame is not the one after the last one.
    pub fn forget(&mut self) {
        self.rests.clear();
    }

    /// Adds the samples of a frame. If it is damaged, they are silent.
    pub fn read(&mut self, data: &[u8], samples: &mut Vec<Sample>) {
        let mut channels = Vec::new();
        if self
            .read_channels(&mut Bits::new(data), &mut channels)
            .is_err()
        {
            self.forget();
            channels.clear();
        }
        mix(&channels, samples);
    }

    fn read_channels(
        &mut self,
        bits: &mut Bits,
        channels: &mut Vec<Channel>,
    ) -> Result<(), &'static str> {
        loop {
            if bits.is_over() || channels.len() > MOST {
                return Err("a frame is damaged");
            }
            match bits.take(3) {
                // One channel, or the one for deep sounds.
                kind @ (0 | 3) => {
                    bits.take(4);
                    let side = Side::read(bits, &self.setup, None)?;
                    let mut lines = self.reader.read(bits, &side)?;
                    shape::shape(&side, &self.setup, &mut lines);
                    let place = if kind == 0 {
                        Place::Middle
                    } else {
                        Place::Nowhere
                    };
                    self.turn(place, &side.frame, &mut lines, channels);
                }
                1 => {
                    bits.take(4);
                    self.read_pair(bits, channels)?;
                }
                2 => return Err("it has channels for several others"),
                4 => {
                    bits.take(4);
                    let is_aligned = bits.is_set();
                    let mut count = bits.take(8);
                    if count == 255 {
                        count += bits.take(8);
                    }
                    if is_aligned {
                        bits.align();
                    }
                    bits.place += count * 8;
                }
                5 => setup::skip_channels(bits),
                6 => {
                    let mut count = bits.take(4);
                    if count == 15 {
                        count += bits.take(8) - 1;
                    }
                    bits.place += count * 8;
                }
                _ => return Ok(()),
            }
        }
    }

    fn read_pair(
        &mut self,
        bits: &mut Bits,
        channels: &mut Vec<Channel>,
    ) -> Result<(), &'static str> {
        let common = if bits.is_set() {
            let frame = Frame::read(bits, &self.setup)?;
            let shared = pair::Shared::read(bits, &frame)?;
            Some((frame, shared))
        } else {
            None
        };
        let frame = common.as_ref().map(|(frame, _)| frame);
        let left_side = Side::read(bits, &self.setup, frame)?;
        let mut left = self.reader.read(bits, &left_side)?;
        let right_side = Side::read(bits, &self.setup, frame)?;
        let mut right = self.reader.read(bits, &right_side)?;
        if let Some((_, shared)) = &common {
            pair::split(shared, &left_side, &right_side, &mut left, &mut right);
        }
        let both = [
            (Place::Left, &left_side, &mut left),
            (Place::Right, &right_side, &mut right),
        ];
        for (place, side, lines) in both {
            shape::shape(side, &self.setup, lines);
            self.turn(place, &side.frame, lines, channels);
        }
        Ok(())
    }

    fn turn(
        &mut self,
        place: Place,
        frame: &Frame,
        lines: &mut Lines,
        channels: &mut Vec<Channel>,
    ) {
        let number = channels.len();
        if self.rests.len() <= number {
            self.rests.resize_with(number + 1, Rest::default);
        }
        channels.push(Channel {
            place,
            is_first: channels.iter().all(|other| other.place != place),
            samples: self.turner.turn(frame, lines, &mut self.rests[number]),
        });
    }
}

/// Puts all channels on two speakers.
fn mix(channels: &[Channel], samples: &mut Vec<Sample>) {
    /// How loud a channel is that is not at the front, in parts of 2^15.
    const QUIETER: i64 = 23_170;
    /// Several channels together would be too loud. This makes room for them.
    const ROOM: i64 = 13_573;

    let heard = channels
        .iter()
        .filter(|channel| channel.place != Place::Nowhere);
    let is_simple = match heard.clone().count() {
        0 | 1 => true,
        2 => heard.clone().all(|channel| channel.place != Place::Middle),
        _ => false,
    };
    let first = samples.len();
    samples.resize(first + SAMPLES, [0; 2]);
    let mut sums = [[0i64; 2]; SAMPLES];
    for channel in heard {
        let factor = match (is_simple, channel.place) {
            (true, _) => 1 << 15,
            (_, Place::Left | Place::Right) if channel.is_first => ROOM,
            _ => (ROOM * QUIETER) >> 15,
        };
        for (sum, &sample) in sums.iter_mut().zip(&channel.samples) {
            let value = i64::from(sample) * factor;
            if channel.place != Place::Right {
                sum[0] += value;
            }
            if channel.place != Place::Left {
                sum[1] += value;
            }
        }
    }
    let shift = 15 + time::MORE_BITS;
    for (sample, sum) in samples[first..].iter_mut().zip(&sums) {
        *sample = sum.map(|sum| {
            let value = (sum + (1 << (shift - 1))) >> shift;
            value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
        });
    }
}
