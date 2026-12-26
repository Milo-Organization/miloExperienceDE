//! Decodes MP3, the third layer of MPEG-1, of MPEG-2 and of what is called 2.5.
//!
//! A frame has one or two halves, and each of those has 576 lines for every channel.
//! They say how much there is of each frequency:
//!
//! - `side` says how the values are stored, and `values` reads them.
//! - `factors` has how loud each of the `bands` is.
//! - `speakers` makes left and right from what they have in common.
//! - `time` turns the lines into moments, and `filter` turns those into samples.

mod bands;
mod factors;
mod filter;
pub mod header;
mod side;
mod speakers;
mod tables;
mod time;
mod values;

use super::Sample;
use super::bits::Bits;
use alloc::boxed::Box;
use alloc::vec::Vec;
use bands::Bands;
use factors::Factors;
use filter::{Filter, Turns};
use header::Header;
use side::Side;
use time::{Rest, Turner};
use values::{Lines, Reader};

/// How far back the values of a frame can start.
const BEFORE: usize = 511;

pub struct Decoder {
    reader: Reader,
    turner: Turner,
    turns: Turns,
    past: Past,
    lines: Box<[Lines; 2]>,
}

/// What a frame needs from those before it.
struct Past {
    bytes: Vec<u8>,
    rests: [Box<Rest>; 2],
    filters: [Filter; 2],
}

impl Past {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            rests: [(); 2].map(|()| Box::new([[0; 18]; 32])),
            filters: [(); 2].map(|()| Filter::new()),
        }
    }
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            reader: Reader::new(),
            turner: Turner::new(),
            turns: Turns::new(),
            past: Past::new(),
            lines: Box::new([[0; 576]; 2]),
        }
    }

    /// Something else comes next.
    pub fn forget(&mut self) {
        self.past = Past::new();
    }

    /// Adds the samples of a whole frame. It is quiet if something is missing.
    pub fn read(&mut self, header: &Header, frame: &[u8], samples: &mut Vec<Sample>) {
        let (start, size) = header.side();
        let first = samples.len();
        samples.resize(first + header.samples(), [0; 2]);
        let samples = &mut samples[first..];
        let Some((side, new)) = frame
            .get(start..)
            .and_then(|rest| rest.split_at_checked(size))
        else {
            return;
        };
        let bands = Bands::new(header.bands);
        let side = Side::read(side, header, &bands);
        let bytes = &mut self.past.bytes;
        let old = bytes.len();
        bytes.extend_from_slice(new);
        if let Some(from) = old.checked_sub(side.before) {
            let bytes = core::mem::take(bytes);
            self.halves(header, &side, &bands, &bytes[from..], samples);
            self.past.bytes = bytes;
        }
        let bytes = &mut self.past.bytes;
        bytes.drain(..bytes.len().saturating_sub(BEFORE));
    }

    fn halves(
        &mut self,
        header: &Header,
        side: &Side,
        bands: &Bands,
        bytes: &[u8],
        samples: &mut [Sample],
    ) {
        let bits = &mut Bits::new(bytes);
        let mut factors = [Factors::default(); 2];
        let mut values = [0; 576];
        let samples = samples.as_chunks_mut::<576>().0;
        for (number, (samples, halves)) in samples.iter_mut().zip(&side.halves).enumerate() {
            for channel in 0..header.channels {
                let half = &halves[channel];
                let end = bits.place + half.length;
                let mut has_extra = half.has_extra;
                let own = &mut factors[channel];
                if header.is_first {
                    // The first half has nothing to share.
                    let shares = if number == 0 { 0 } else { side.shares[channel] };
                    *own = Factors::read(bits, half, shares, own);
                } else {
                    let is_direction = header.has_directions && channel == 1;
                    (*own, has_extra) = Factors::read_later(bits, half, is_direction);
                }
                self.reader.read(bits, half, end, &mut values);
                bits.place = end;
                let lines = &mut self.lines[channel];
                self.reader
                    .lines(&values, half, has_extra, own, bands, lines);
            }
            if header.channels == 2 {
                speakers::split(header, &halves[1], &factors[1], bands, &mut self.lines);
            }
            self.play(header, halves, samples);
        }
    }

    /// Turns the lines of one half into samples.
    fn play(&mut self, header: &Header, halves: &[side::Half; 2], samples: &mut [Sample; 576]) {
        let past = &mut self.past;
        for channel in 0..header.channels {
            let lines = &mut self.lines[channel];
            let rest = &mut past.rests[channel];
            let moments = self.turner.turn(lines, &halves[channel], rest);
            let parts = samples.as_chunks_mut::<32>().0;
            for (bands, part) in moments.iter().zip(parts) {
                let values = past.filters[channel].add(&self.turns, bands);
                for (sample, value) in part.iter_mut().zip(values) {
                    sample[channel] = value;
                }
            }
        }
        if header.channels == 1 {
            samples
                .iter_mut()
                .for_each(|sample| *sample = [sample[0]; 2]);
        }
    }
}
