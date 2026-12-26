//! What is known about a file so far: its format, how long it is, and where to start for
//! some moment.

use super::bytes::Bytes;
use super::movie;
use super::mp3::header::{Header, SIZE};
use super::wav::{Format, Found};
use crate::video::movie as films;
use crate::video::movie::Movie;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// The guide knows where every one of so many frames is.
const STEP: usize = 32;
/// How far into the file the first frame can be, after what is known to be no sound.
const FURTHEST: usize = 256 << 10;
/// Decoders make this much silence before the first sample.
const DELAY: usize = 529;

/// A file of frames, one after the other.
pub struct Frames {
    pub first: Header,
    start: usize,
    /// Where the next frame should be that nobody has looked at.
    next: usize,
    places: Vec<usize>,
    count: usize,
    /// How many there are, if the file says so.
    promised: Option<usize>,
    /// Samples at the start and at the end that belong to nothing.
    pub quiet: (usize, usize),
}

#[derive(Default)]
pub enum Guide {
    #[default]
    Unknown,
    Wav(Format),
    Mp3(Frames),
    Movie(Box<Movie>),
    /// A film, but what is needed to play it comes after this place.
    Later(usize),
    /// Nothing that can be played.
    Nothing,
}

impl Guide {
    /// Looks at what is new.
    pub fn look(&mut self, bytes: &Bytes, is_whole: bool) {
        if let Self::Later(from) = *self {
            *self = Self::movie(bytes, from);
        }
        if let Self::Unknown = self {
            *self = Self::find(bytes);
        }
        if is_whole && matches!(self, Self::Unknown | Self::Later(_)) {
            *self = Self::Nothing;
        }
        match self {
            Self::Mp3(frames) => frames.look(bytes),
            Self::Movie(movie) => movie.look(bytes, is_whole),
            _ => {}
        }
    }

    fn movie(bytes: &Bytes, from: usize) -> Self {
        match Movie::find(bytes, from) {
            films::Found::Movie(movie) => Self::Movie(movie),
            films::Found::Later(from) => Self::Later(from),
            films::Found::Nothing => Self::Nothing,
        }
    }

    /// Is enough there of the file to show how it looks and how long it is?
    pub fn has_start(&self, bytes: &Bytes) -> bool {
        match self {
            Self::Unknown | Self::Later(_) => false,
            Self::Movie(movie) => movie.start().is_some_and(|start| bytes.len() >= start),
            _ => true,
        }
    }

    fn find(bytes: &Bytes) -> Self {
        let Some(start) = bytes.get::<12>(0) else {
            return Self::Unknown;
        };
        if start.starts_with(b"RIFF") && start.ends_with(b"WAVE") {
            return match Format::find(bytes) {
                Found::Format(format) => Self::Wav(format),
                Found::Later => Self::Unknown,
                Found::Nothing => Self::Nothing,
            };
        }
        // These start like nothing else, so there is no need to look for frames.
        let others: [&[u8]; 4] = [b"OggS", b"fLaC", b"RIFF", &[0x1A, 0x45, 0xDF, 0xA3]];
        if others.iter().any(|other| start.starts_with(other)) {
            return Self::Nothing;
        }
        if [b"ftyp", b"moov", b"mdat"].contains(&&start[4..8].try_into().unwrap_or([0; 4])) {
            return Self::movie(bytes, 0);
        }
        // The name of the song and its picture can come first.
        let mut from = 0;
        while let Some([b'I', b'D', b'3', _, _, flags, size @ ..]) = bytes.get::<10>(from) {
            let size = size
                .iter()
                .fold(0, |sum, byte| sum << 7 | usize::from(byte & 127));
            from += 10 + size + if flags & 16 != 0 { 10 } else { 0 };
        }
        for place in from..from + FURTHEST {
            let Some(bytes_here) = bytes.get::<SIZE>(place) else {
                return Self::Unknown;
            };
            let Some(first) = Header::read(&bytes_here) else {
                continue;
            };
            // Other things can look like a frame, but hardly twice.
            let Some(next) = bytes.get::<SIZE>(place + first.size) else {
                return Self::Unknown;
            };
            if Header::read(&next).is_some_and(|next| next.is_like(&first)) {
                return Self::Mp3(Frames::new(bytes, first, place));
            }
        }
        Self::Nothing
    }

    pub fn rate(&self, bytes: &Bytes) -> Option<u32> {
        match self {
            Self::Wav(format) => Some(format.rate),
            Self::Mp3(frames) => Some(frames.first.rate),
            Self::Movie(movie) => movie::rate(movie, bytes),
            _ => None,
        }
    }

    /// How many samples there are. `size` is that of the file, if it is known. Until all
    /// of the file is there, this can be a guess.
    pub fn length(&self, bytes: &Bytes, size: Option<usize>, is_whole: bool) -> Option<u64> {
        let size = if is_whole { Some(bytes.len()) } else { size };
        match self {
            Self::Wav(format) => {
                let there = size.map(|size| size.saturating_sub(format.start));
                let count = match (format.size, there) {
                    (Some(said), Some(there)) => said.min(there),
                    (said, there) => said.or(there)?,
                };
                Some((count / format.step()) as u64)
            }
            Self::Mp3(frames) => {
                let count = match frames.promised {
                    _ if is_whole => frames.count,
                    Some(count) => count,
                    None => {
                        let (seen, all) = (frames.next - frames.start, size? - frames.start);
                        (frames.count as u64 * all as u64 / seen.max(1) as u64) as usize
                    }
                };
                let count = count * frames.first.samples();
                Some(count.saturating_sub(frames.quiet.0 + frames.quiet.1) as u64)
            }
            Self::Movie(movie) => Some(movie.time * u64::from(movie::rate(movie, bytes)?) / 1000),
            _ => None,
        }
    }
}

impl Frames {
    fn new(bytes: &Bytes, first: Header, start: usize) -> Self {
        let mut frames = Self {
            first,
            start,
            next: start,
            places: Vec::new(),
            count: 0,
            promised: None,
            quiet: (0, 0),
        };
        frames.read_note(bytes);
        frames
    }

    /// Many files start with a frame that has no sound, but says how much there is.
    fn read_note(&mut self, bytes: &Bytes) {
        let (start, size) = self.first.side();
        let place = self.start + start + size;
        let Some([a, b, c, d, _, _, _, flags, count @ ..]) = bytes.get::<12>(place) else {
            return;
        };
        if !matches!(&[a, b, c, d], b"Xing" | b"Info") {
            return;
        }
        (self.start, self.next) = (self.start + self.first.size, self.next + self.first.size);
        if flags & 1 != 0 {
            self.promised = Some(u32::from_be_bytes(count) as usize).filter(|&count| count > 0);
        }
        // These are there or not: the count, the size, a table and the quality. Then come
        // the name of the program that made the file, and what it added.
        let sizes = [4, 4, 100, 4].into_iter().enumerate();
        let before: usize = sizes
            .filter(|(bit, _)| flags >> bit & 1 != 0)
            .map(|(_, size)| size)
            .sum();
        let more = bytes.get::<24>(place + 8 + before);
        if let Some(more) = more.filter(|more| more[0] != 0) {
            let [one, two, three] = [21, 22, 23].map(|at| usize::from(more[at]));
            let quiet = (one << 4 | two >> 4, (two & 15) << 8 | three);
            if quiet != (0, 0) {
                self.quiet = (quiet.0 + DELAY, quiet.1.saturating_sub(DELAY));
            }
        }
    }

    fn look(&mut self, bytes: &Bytes) {
        while let Some((place, header)) = self.frame_from(bytes, self.next) {
            // It counts when all of it is there.
            if place + header.size > bytes.len() {
                self.next = place;
                break;
            }
            if self.count.is_multiple_of(STEP) {
                self.places.push(place);
            }
            self.count += 1;
            self.next = place + header.size;
        }
    }

    /// The first frame at a place or after it.
    pub fn frame_from(&self, bytes: &Bytes, from: usize) -> Option<(usize, Header)> {
        (from..)
            .map_while(|place| Some((place, bytes.get::<SIZE>(place)?)))
            .find_map(|(place, start)| {
                let header = Header::read(&start)?;
                header.is_like(&self.first).then_some((place, header))
            })
    }

    /// Where a frame starts, if it is there already.
    pub fn place_of(&self, bytes: &Bytes, number: usize) -> Option<usize> {
        if number >= self.count {
            return None;
        }
        let mut place = self.places[number / STEP];
        for _ in 0..number % STEP {
            let (at, header) = self.frame_from(bytes, place)?;
            place = at + header.size;
        }
        Some(place)
    }
}
