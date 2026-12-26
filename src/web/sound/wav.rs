//! WAV files, which have the samples just as they are.

use super::Sample;
use super::bytes::Bytes;

/// How one number is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Number {
    /// Whole numbers with so many bytes. A single one has its zero at 128.
    Whole(usize),
    /// With a point, and with 4 or 8 bytes.
    Point(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Format {
    pub rate: u32,
    channels: usize,
    number: Number,
    /// Where the samples are.
    pub start: usize,
    /// How many bytes there are, if the file knows.
    pub size: Option<usize>,
}

/// What came out of a look at the start of a file.
pub enum Found {
    Format(Format),
    /// More of the file has to come first.
    Later,
    /// This is something else, or nothing that can be played.
    Nothing,
}

/// More speakers than this make no sense.
const MOST_CHANNELS: u16 = 8;
const MOST_RATE: u32 = 192_000;

impl Format {
    pub fn find(bytes: &Bytes) -> Found {
        let mut format = None;
        let mut place = 12;
        loop {
            let Some([a, b, c, d, size @ ..]) = bytes.get::<8>(place) else {
                return Found::Later;
            };
            let size = u32::from_le_bytes(size) as usize;
            place += 8;
            match &[a, b, c, d] {
                b"fmt " => {
                    let Some(start) = bytes.get::<16>(place) else {
                        return Found::Later;
                    };
                    // A longer one can have the real kind further back.
                    let more = bytes.get::<26>(place).filter(|_| size >= 26);
                    let kind = more.map(|more| u16::from_le_bytes([more[24], more[25]]));
                    format = Self::read(&start, kind);
                    if format.is_none() {
                        return Found::Nothing;
                    }
                }
                b"data" => {
                    let Some(format) = format else {
                        return Found::Nothing;
                    };
                    // Programs that do not know it yet write one of these.
                    let size = Some(size).filter(|size| !matches!(size, 0 | 0x7FFF_0000..));
                    return Found::Format(Self {
                        start: place,
                        size,
                        ..format
                    });
                }
                _ => {}
            }
            // Everything starts at an even place.
            place = place.saturating_add(size).saturating_add(size % 2);
        }
    }

    fn read(start: &[u8; 16], real_kind: Option<u16>) -> Option<Self> {
        let half = |at: usize| u16::from_le_bytes([start[at], start[at + 1]]);
        let kind = match half(0) {
            0xFFFE => real_kind?,
            kind => kind,
        };
        let (channels, bits) = (half(2), half(14));
        let rate = u32::from_le_bytes([start[4], start[5], start[6], start[7]]);
        let number = match (kind, bits) {
            (1, 8 | 16 | 24 | 32) => Number::Whole(usize::from(bits / 8)),
            (3, 32 | 64) => Number::Point(usize::from(bits / 8)),
            _ => return None,
        };
        let is_fine = (1..=MOST_CHANNELS).contains(&channels) && (1000..=MOST_RATE).contains(&rate);
        is_fine.then_some(Self {
            rate,
            channels: channels.into(),
            number,
            start: 0,
            size: None,
        })
    }

    /// How many bytes all channels need for one moment.
    pub fn step(&self) -> usize {
        let (Number::Whole(size) | Number::Point(size)) = self.number;
        self.channels * size
    }

    /// Makes a sample from the bytes of one moment.
    pub fn sample(&self, bytes: &[u8]) -> Sample {
        let size = self.step() / self.channels;
        let value = |channel: usize| self.number.read(&bytes[channel * size..][..size]);
        match self.channels {
            1 => [value(0); 2],
            2 => [value(0), value(1)],
            // The third one is in the middle, where voices are.
            _ => {
                let middle = i32::from(value(2)) * 181 / 256;
                [0, 1].map(|side| {
                    let sum = i32::from(value(side)) + middle;
                    sum.clamp(i16::MIN.into(), i16::MAX.into()) as i16
                })
            }
        }
    }
}

impl Number {
    fn read(self, bytes: &[u8]) -> i16 {
        match (self, bytes) {
            (Self::Whole(_), &[byte]) => (i16::from(byte) - 128) << 8,
            // The highest two bytes are at the end.
            (Self::Whole(_), &[.., low, high]) => i16::from_le_bytes([low, high]),
            (Self::Point(4), &[a, b, c, d]) => {
                (f32::from_le_bytes([a, b, c, d]) * 32768.0).clamp(-32768.0, 32767.0) as i16
            }
            (Self::Point(8), &[a, b, c, d, e, f, g, h]) => {
                let value = f64::from_le_bytes([a, b, c, d, e, f, g, h]);
                (value * 32768.0).clamp(-32768.0, 32767.0) as i16
            }
            _ => 0,
        }
    }
}
