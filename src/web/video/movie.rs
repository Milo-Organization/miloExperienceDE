//! What is known about a film: its pictures, its sound, and how much of both there is.

use super::mp4::{self, Kind, Piece, Track, parts};
use super::ranges::{self, Ranges};
use crate::sound::bytes::Bytes;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

/// The part that says where everything is should not need more than this.
const MOST: u64 = 64 << 20;
/// How long something is that does not end, in milliseconds. That is some 34 years.
pub const ENDLESS: u64 = 1 << 40;
/// Streams do not have to start exactly where they say, in microseconds.
const LATE_START: i64 = 1_000_000;

pub struct Movie {
    pub pictures: Option<Pictures>,
    pub sound: Option<Track>,
    /// How long it is, in milliseconds.
    pub time: u64,
    growth: Growth,
}

/// Where more of it can come from.
enum Growth {
    /// Everything is known.
    Whole,
    /// The file comes in parts, and the next one is at this place. `knows_time` is for
    /// files that say how long they will be.
    Parts { next: usize, knows_time: bool },
    /// A script adds to it. These parts of the time are there, in microseconds.
    Stream(Ranges),
}

pub struct Pictures {
    pub track: Track,
    /// The numbers of the pieces in the order in which they are seen.
    order: Vec<u32>,
}

/// What came out of looking for one.
pub enum Found {
    Movie(Box<Movie>),
    /// The part that says where everything is comes after this place, which is not there
    /// yet.
    Later(usize),
    Nothing,
}

/// The time of a piece in milliseconds.
pub fn time(track: &Track, piece: &Piece) -> i64 {
    // The step before this is still the time of the picture before.
    piece
        .time
        .saturating_mul(1000)
        .div_euclid(i64::from(track.rate))
}

/// Reads all of a box that is not larger than it should be. Fails with the place to
/// look at again if it is not there yet.
fn inside(bytes: &Bytes, at: usize, found: &mp4::Box) -> Option<Vec<u8>> {
    let length = found.length.filter(|&length| length < MOST)?;
    if bytes.len() < at + length as usize {
        return None;
    }
    let mut data = vec![0; (length - found.start) as usize];
    bytes.read(at + found.start as usize, &mut data);
    Some(data)
}

/// The box at a place, and where it ends.
fn box_at(bytes: &Bytes, at: usize) -> Option<(mp4::Box, Option<usize>)> {
    let mut start = [0; 16];
    let count = bytes.read(at, &mut start);
    let found = mp4::Box::read(&start[..count])?;
    let end = found
        .length
        .and_then(|length| at.checked_add(length as usize));
    Some((found, end))
}

impl Movie {
    /// Looks for a film. `from` is a place that is known from before, or zero.
    pub fn find(bytes: &Bytes, mut from: usize) -> Found {
        loop {
            let Some((found, end)) = box_at(bytes, from) else {
                return Found::Later(from);
            };
            let Some(end) = end else {
                return Found::Nothing;
            };
            if found.kind == *b"moov" {
                if end - from >= MOST as usize {
                    return Found::Nothing;
                }
                let Some(data) = inside(bytes, from, &found) else {
                    return Found::Later(from);
                };
                return Self::new(&data, end)
                    .map_or(Found::Nothing, |movie| Found::Movie(Box::new(movie)));
            }
            from = end;
        }
    }

    /// One that scripts add to.
    pub fn stream() -> Self {
        Self {
            pictures: None,
            sound: None,
            time: ENDLESS,
            growth: Growth::Stream(Ranges::new()),
        }
    }

    /// `data` says where everything is, and `end` is the place after it.
    fn new(data: &[u8], end: usize) -> Option<Self> {
        let (time, has_parts) = mp4::length(data);
        let mut movie = Self {
            pictures: None,
            sound: None,
            time: time.filter(|_| has_parts).unwrap_or(0),
            growth: match has_parts {
                true => Growth::Parts {
                    next: end,
                    knows_time: time.is_some(),
                },
                false => Growth::Whole,
            },
        };
        for track in mp4::read(data) {
            if track.pieces.is_empty() && !has_parts {
                continue;
            }
            match track.kind {
                Kind::H264 if movie.pictures.is_none() => {
                    movie.pictures = Some(Pictures::new(track));
                }
                Kind::Aac | Kind::Mp3 if movie.sound.is_none() => movie.sound = Some(track),
                _ => {}
            }
        }
        movie.find_time();
        let has_something = movie.pictures.is_some() || movie.sound.is_some();
        (has_something && (has_parts || movie.time > 0)).then_some(movie)
    }

    /// The time is at least as long as everything that is there.
    fn find_time(&mut self) {
        let pictures = self.pictures.as_ref().and_then(Pictures::end);
        let sound = self.sound.as_ref().and_then(|track| {
            let last = track.pieces.last()?;
            Some(end_of(track, last))
        });
        self.time = self.time.max(pictures.max(sound).unwrap_or(0));
    }

    /// Looks at what is new in a file that comes in parts.
    pub fn look(&mut self, bytes: &Bytes, is_whole: bool) {
        let Growth::Parts { next, .. } = &mut self.growth else {
            return;
        };
        let mut is_new = false;
        while let Some((found, end)) = box_at(bytes, *next) {
            if found.kind == *b"moof" {
                let Some(data) = inside(bytes, *next, &found) else {
                    break;
                };
                let pictures = self.pictures.as_mut().map(|pictures| &mut pictures.track);
                for track in pictures.into_iter().chain(&mut self.sound) {
                    let new = parts::read(&data, *next as u64, track);
                    track.pieces.extend(new);
                }
                is_new = true;
            }
            let Some(end) = end else {
                break;
            };
            *next = end;
        }
        if is_new {
            if let Some(pictures) = &mut self.pictures {
                pictures.sort();
            }
            self.find_time();
        }
        if is_whole {
            // Now everything is known, whatever it said before.
            self.growth = Growth::Whole;
            if self
                .pictures
                .iter()
                .any(|pictures| !pictures.track.pieces.is_empty())
                || self.sound.is_some()
            {
                self.time = 0;
                self.find_time();
            }
        }
    }

    /// Is it known when it ends?
    pub fn knows_time(&self) -> bool {
        !matches!(
            self.growth,
            Growth::Parts {
                knows_time: false,
                ..
            }
        )
    }

    /// Can there be more pieces than those that are known?
    pub fn is_growing(&self) -> bool {
        !matches!(self.growth, Growth::Whole)
    }

    pub fn is_stream(&self) -> bool {
        matches!(self.growth, Growth::Stream(_))
    }

    /// The parts of the time that are there of a stream, in microseconds.
    pub fn ranges(&self) -> Option<&Ranges> {
        match &self.growth {
            Growth::Stream(ranges) => Some(ranges),
            _ => None,
        }
    }

    /// Something in a stream changed. At its end, a bit can be missing in one of both.
    pub fn renew(&mut self, has_ended: bool) {
        let mut both = [
            self.pictures.as_ref().map(Pictures::ranges),
            self.sound.as_ref().map(ranges::of),
        ];
        let ends = both.iter().flatten().filter_map(|ranges| ranges.last());
        let end = ends.map(|last| last.1).max().unwrap_or(0);
        if has_ended {
            for last in both
                .iter_mut()
                .flatten()
                .filter_map(|ranges| ranges.last_mut())
            {
                last.1 = end;
            }
            self.time = (end.max(0) as u64).div_ceil(1000);
        }
        self.time = self.time.max(end.max(0) as u64 / 1000);
        let [pictures, sound] = both;
        self.growth = Growth::Stream(match (pictures, sound) {
            (Some(one), Some(two)) => ranges::in_both(&one, &two),
            (one, two) => one.or(two).unwrap_or_default(),
        });
    }

    /// Is a moment there, in milliseconds? Only streams have holes.
    pub fn has(&self, now: u64) -> bool {
        let Some(ranges) = self.ranges() else {
            return true;
        };
        let now = i64::try_from(now).unwrap_or(i64::MAX).saturating_mul(1000);
        let mut parts = ranges.iter();
        parts.any(|part| {
            let from = if part.0 <= LATE_START { 0 } else { part.0 };
            // The last step of a millisecond is still in it.
            (from..part.1).contains(&now) || (from..part.1).contains(&(now + 999))
        })
    }

    /// How much of the file is needed to show the first picture.
    pub fn start(&self) -> Option<usize> {
        let Some(pictures) = &self.pictures else {
            return Some(0);
        };
        let first = pictures.track.pieces.first()?;
        Some((first.place + u64::from(first.length)) as usize)
    }

    /// The size of the pictures at a time in milliseconds.
    pub fn size(&self, now: u64) -> Option<(i32, i32)> {
        let track = &self.pictures.as_ref()?.track;
        let piece = self.pictures.as_ref()?.at(now);
        let format = piece.map_or(0, |piece| track.pieces[piece].format);
        let (width, height) = track.formats.get(usize::from(format))?.size;
        (width > 0 && height > 0).then_some((width as i32, height as i32))
    }
}

/// When a piece ends, in milliseconds.
fn end_of(track: &Track, piece: &Piece) -> u64 {
    let end = piece.time.max(0) as u64 + u64::from(piece.steps);
    end.saturating_mul(1000) / u64::from(track.rate)
}

impl Pictures {
    pub fn new(track: Track) -> Self {
        let mut pictures = Self {
            track,
            order: Vec::new(),
        };
        pictures.sort();
        pictures
    }

    /// Puts new pieces in their order. This is fast for what is almost in order.
    pub fn sort(&mut self) {
        let pieces = &self.track.pieces;
        if self.order.len() > pieces.len() || self.track.version > 0 {
            self.order.clear();
        }
        self.order
            .extend(self.order.len() as u32..pieces.len() as u32);
        self.order
            .sort_by_key(|&number| pieces[number as usize].time);
    }

    fn piece(&self, number: u32) -> &Piece {
        &self.track.pieces[number as usize]
    }

    pub fn ranges(&self) -> Ranges {
        ranges::join(self.order.iter().map(|&number| self.piece(number)))
    }

    /// When the last one ends, in milliseconds.
    fn end(&self) -> Option<u64> {
        let last = self.piece(*self.order.last()?);
        Some(end_of(&self.track, last))
    }

    /// How many have had their turn at a time in milliseconds.
    fn count_until(&self, now: u64) -> usize {
        let is_before = |&number: &u32| time(&self.track, self.piece(number)) <= now as i64;
        self.order.partition_point(is_before)
    }

    /// The number of the piece that should be seen at a time in milliseconds.
    pub fn at(&self, now: u64) -> Option<usize> {
        let place = self.count_until(now).max(1) - 1;
        Some(*self.order.get(place)? as usize)
    }

    /// When the next picture has its turn.
    pub fn next_after(&self, now: u64) -> Option<u64> {
        let next = self.order.get(self.count_until(now))?;
        Some(time(&self.track, self.piece(*next)) as u64)
    }

    /// Where decoding has to start for a piece.
    pub fn start_for(&self, piece: usize) -> usize {
        let mut before = self.track.pieces[..=piece].iter().rev();
        let back = before.position(|piece| piece.is_start);
        back.map_or(0, |back| piece - back)
    }
}
