//! Reads the sound of a film.

use super::aac;
use super::bytes::Bytes;
use super::mp3;
use super::mp3::header::{Header, SIZE};
use super::{Sample, reader::COUNT};
use crate::video::movie::Movie;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

/// Films without sound get this many samples in a second that nobody can hear, because the
/// pictures follow the sound.
const QUIET_RATE: u32 = 48_000;
/// How many pieces before the wanted one a decoder has to see.
const BEFORE: usize = 3;
/// A piece like this cannot be real.
const LARGEST: u32 = 64 << 10;

/// The rate of what comes out.
pub fn rate(movie: &Movie, bytes: &Bytes) -> Option<u32> {
    let Some(track) = &movie.sound else {
        return Some(QUIET_RATE);
    };
    let setup = &track.formats.first()?.setup;
    if let Ok(setup) = aac::setup::Setup::read(setup) {
        return Some(setup.rate);
    }
    if !setup.is_empty() {
        // Nobody here knows this kind, but the pictures can still be seen.
        return Some(QUIET_RATE);
    }
    let first = bytes.get::<SIZE>(track.pieces.first()?.place as usize)?;
    Some(Header::read(&first).map_or(QUIET_RATE, |header| header.rate))
}

impl Decoder {
    /// One for a setup, and the rate that it has, if that is known before.
    fn new(setup: &[u8]) -> (Self, Option<u32>) {
        if setup.is_empty() {
            return (Self::Mp3(Box::new(mp3::Decoder::new())), None);
        }
        match aac::Decoder::new(setup) {
            Ok(decoder) => {
                let rate = decoder.setup.rate;
                (Self::Aac(Box::new(decoder)), Some(rate))
            }
            Err(_) => (Self::None, None),
        }
    }
}

enum Decoder {
    Aac(Box<aac::Decoder>),
    Mp3(Box<mp3::Decoder>),
    None,
}

#[derive(Default)]
pub struct Reader {
    /// The decoder, the format that it is for, and its rate.
    decoder: Option<(u16, (Decoder, Option<u32>))>,
    place: Option<Place>,
}

struct Place {
    /// The next piece.
    piece: usize,
    /// It does not follow the one before. This is how many samples to forget then.
    is_new: bool,
    skip: usize,
    /// The version of the track that the number is for, and the name of the last piece.
    version: u32,
    last: Option<u64>,
}

/// Makes sound of one rate from that of another. This is only for streams that change
/// theirs, which is rare, so it does not have to be perfect.
fn change_rate(samples: &mut Vec<Sample>, first: usize, from: u32, to: u32) {
    let old = samples.split_off(first);
    let count = old.len() as u64 * u64::from(to) / u64::from(from.max(1));
    for at in 0..count {
        let place = at * u64::from(from) * 256 / u64::from(to.max(1));
        let (whole, share) = ((place / 256) as usize, (place % 256) as i32);
        let (one, two) = (old[whole], old[(whole + 1).min(old.len() - 1)]);
        let mix = |one: i16, two: i16| {
            ((i32::from(one) * (256 - share) + i32::from(two) * share) >> 8) as i16
        };
        samples.push([mix(one[0], two[0]), mix(one[1], two[1])]);
    }
}

impl Reader {
    /// The next samples are from another place.
    pub fn forget(&mut self) {
        self.place = None;
    }

    /// Adds samples from one on. Returns nothing if they are not there yet.
    pub fn read(
        &mut self,
        bytes: &Bytes,
        movie: &Movie,
        rate: u32,
        now: u64,
        samples: &mut Vec<Sample>,
    ) -> Option<()> {
        let quiet = |samples: &mut Vec<Sample>, count: usize| {
            samples.resize(samples.len() + count.min(COUNT), [0; 2]);
            Some(())
        };
        if !movie.has(now * 1000 / u64::from(rate.max(1))) {
            return None;
        }
        let Some(track) = &movie.sound else {
            return quiet(samples, COUNT);
        };
        let start = |piece: usize| {
            let time = i128::from(track.pieces[piece].time) * i128::from(rate);
            time.div_euclid(i128::from(track.rate)) as i64
        };
        let now = now as i64;
        // So much can come from rounding, or from streams that are not exact.
        let small = i64::from(rate / if movie.is_stream() { 25 } else { 4 });
        if let Some(place) = &mut self.place
            && place.version != track.version
        {
            // The numbers are others now, but the last piece may still be there.
            let mut pieces = track.pieces.iter();
            let last = pieces.position(|piece| Some(piece.place) == place.last);
            place.version = track.version;
            match last {
                Some(last) => place.piece = last + 1,
                None => self.place = None,
            }
        }
        let place = self.place.get_or_insert_with(|| {
            // Times only go up, so half of them can be left out each time.
            let (mut low, mut high) = (0, track.pieces.len());
            while low < high {
                let middle = usize::midpoint(low, high);
                if start(middle) <= now {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            match &mut self.decoder {
                Some((_, (Decoder::Aac(decoder), _))) => decoder.forget(),
                Some((_, (Decoder::Mp3(decoder), _))) => decoder.forget(),
                _ => {}
            }
            let end = |piece: usize| {
                let steps = i64::from(track.pieces[piece].steps) * i64::from(rate);
                start(piece) + steps / i64::from(track.rate)
            };
            // What comes before a hole does not lead to what comes after it.
            let mut piece = low;
            for _ in 0..=BEFORE {
                let next = if piece == low { now } else { start(piece) };
                if piece == 0 || end(piece - 1) + small < next {
                    break;
                }
                piece -= 1;
            }
            Place {
                piece,
                is_new: true,
                skip: 0,
                version: track.version,
                last: None,
            }
        });
        loop {
            let Some(piece) = track.pieces.get(place.piece) else {
                // The pictures can go on for longer, but other files can still get more.
                let is_missing = movie.is_growing() && !movie.is_stream();
                return if is_missing {
                    None
                } else {
                    quiet(samples, COUNT)
                };
            };
            let ahead = start(place.piece) - now;
            if ahead > 0 && (place.is_new || ahead > small) {
                return quiet(samples, ahead.min(COUNT as i64) as usize);
            }
            if place.is_new {
                (place.is_new, place.skip) = (false, -ahead as usize);
            } else if movie.is_stream() && ahead < -small && place.skip == 0 {
                // This was heard already.
                place.piece += 1;
                continue;
            }
            let mut data = vec![0; piece.length.min(LARGEST) as usize];
            if bytes.read(piece.place as usize, &mut data) < data.len() {
                return None;
            }
            place.piece += 1;
            place.last = Some(piece.place);
            let known = self.decoder.as_ref().map(|decoder| decoder.0);
            if known != Some(piece.format) {
                let format = track.formats.get(usize::from(piece.format));
                let setup = format.map_or(&[][..], |format| &format.setup);
                self.decoder = Some((piece.format, Decoder::new(setup)));
            }
            let first = samples.len();
            let mut own_rate = None;
            match &mut self.decoder {
                Some((_, (Decoder::Aac(decoder), known))) => {
                    decoder.read(&data, samples);
                    own_rate = *known;
                }
                Some((_, (Decoder::Mp3(decoder), _))) => {
                    let header = Header::read(&data);
                    if let Some(header) = header.filter(|header| header.size <= data.len()) {
                        decoder.read(&header, &data[..header.size], samples);
                        own_rate = Some(header.rate);
                    }
                }
                _ => return quiet(samples, COUNT),
            }
            if let Some(own) = own_rate.filter(|&own| own != rate && samples.len() > first) {
                change_rate(samples, first, own, rate);
            }
            let skip = place.skip.min(samples.len() - first);
            samples.drain(first..first + skip);
            place.skip -= skip;
            if samples.len() > first {
                return Some(());
            }
        }
    }
}
