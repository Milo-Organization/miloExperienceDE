//! Films that scripts put together from small parts, as they get them from a server.

use super::movie::{ENDLESS, Movie, Pictures};
use super::mp4::{self, Box, Format, Kind, Piece, Track, parts};
use super::ranges::{self, Ranges};
use crate::sound::file::{Content, File, State};
use crate::sound::guide::Guide;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// Times have this many steps in a second, whatever the parts say.
const STEPS: i64 = 1_000_000;
/// More than this does not have to be in the memory, so scripts have to take something out.
const MOST: usize = 96 << 20;
/// A script can give so much at once. More of it would be damaged.
const LARGEST: usize = 64 << 20;
/// The boxes that parts are made of. Anything else is something damaged.
const KINDS: [[u8; 4]; 17] = [
    *b"ftyp", *b"styp", *b"moov", *b"moof", *b"mdat", *b"sidx", *b"ssix", *b"free", *b"skip",
    *b"uuid", *b"emsg", *b"prft", *b"pssh", *b"mfra", *b"meta", *b"wide", *b"pdin",
];

pub struct Stream {
    pub file: Arc<File>,
    /// Scripts often have one for the pictures and one for the sound.
    sources: Vec<Source>,
    /// It waits here until all sources know what they bring.
    movie: Option<alloc::boxed::Box<Movie>>,
    number: i32,
    has_ended: bool,
}

/// What a script can add parts to.
#[derive(Default)]
struct Source {
    number: i32,
    /// What is not a whole box yet.
    rest: Vec<u8>,
    tracks: Vec<Own>,
}

/// A track that comes from a source.
struct Own {
    /// How the last start of the source described it.
    track: Track,
    /// Which format of the whole stream that is.
    format: u16,
    has_pictures: bool,
}

/// How a script wants the times of new parts, in microseconds.
#[derive(Clone, Copy)]
pub struct Wish {
    /// Gets added to all times.
    pub offset: i64,
    /// New parts start here, whatever they say themselves.
    pub start: Option<i64>,
    /// Only what is in between counts.
    pub window: (i64, i64),
}

impl Default for Stream {
    fn default() -> Self {
        Self {
            file: Arc::new(File::stream()),
            sources: Vec::new(),
            movie: Some(alloc::boxed::Box::new(Movie::stream())),
            number: 0,
            has_ended: false,
        }
    }
}

/// The film, wherever it is now.
fn movie_of<'a>(
    waiting: &'a mut Option<alloc::boxed::Box<Movie>>,
    guide: &'a mut Guide,
) -> Option<&'a mut Movie> {
    match guide {
        Guide::Movie(movie) => Some(movie),
        _ => waiting.as_deref_mut(),
    }
}

impl Stream {
    /// Returns the number of the new source.
    pub fn add_source(&mut self) -> i32 {
        self.number += 1;
        self.sources.push(Source {
            number: self.number,
            ..Source::default()
        });
        self.number
    }

    /// Takes a source away, with all that it brought.
    pub fn end_source(&mut self, number: i32) {
        self.take_out(number, i64::MIN, i64::MAX);
        self.sources.retain(|source| source.number != number);
        // Without this, everything else would wait for what it brought.
        self.change(|_, movie, sources| {
            let mut tracks = sources.iter().flat_map(|source| &source.tracks);
            let (mut has_pictures, mut has_sound) = (false, false);
            for own in &mut tracks {
                has_pictures |= own.has_pictures;
                has_sound |= !own.has_pictures;
            }
            movie.pictures.take_if(|_| !has_pictures);
            movie.sound.take_if(|_| !has_sound);
        });
        self.settle();
    }

    /// Changes the film, and tells everyone.
    fn change<T>(
        &mut self,
        act: impl FnOnce(&mut Content, &mut Movie, &mut [Source]) -> T,
    ) -> Option<T> {
        let file = self.file.clone();
        let mut content = file.content.lock();
        // It must not be in there while both change.
        let (mut movie, was_ready) = match core::mem::take(&mut content.guide) {
            Guide::Movie(movie) => (movie, true),
            _ => (self.movie.take()?, false),
        };
        let result = act(&mut content, &mut movie, &mut self.sources);
        movie.renew(self.has_ended);
        if was_ready {
            content.guide = Guide::Movie(movie);
        } else {
            self.movie = Some(movie);
        }
        drop(content);
        file.tell();
        Some(result)
    }

    /// The film can play as soon as all sources know what they bring.
    fn settle(&mut self) {
        let is_ready =
            !self.sources.is_empty() && self.sources.iter().all(|source| !source.tracks.is_empty());
        if is_ready && let Some(movie) = self.movie.take() {
            self.file.content.lock().guide = Guide::Movie(movie);
            self.file.tell();
        }
    }

    /// Adds data to a source. It can end anywhere. Returns where the new parts start and
    /// end, if there are any.
    pub fn add(
        &mut self,
        number: i32,
        data: &[u8],
        wish: Wish,
    ) -> Result<Option<(i64, i64)>, &'static str> {
        self.set_end(false);
        let place = self
            .sources
            .iter()
            .position(|source| source.number == number);
        let place = place.ok_or("there is no such source")?;
        let result = self.change(|content, movie, sources| {
            let source = &mut sources[place];
            if source.rest.len() + data.len() > LARGEST {
                return Err("it is too large");
            }
            source.rest.extend_from_slice(data);
            source.read(content, movie, wish)
        });
        self.settle();
        result.unwrap_or(Ok(None))
    }

    /// Forgets what is not a whole part yet.
    pub fn reset(&mut self, number: i32) {
        if let Some(source) = self
            .sources
            .iter_mut()
            .find(|source| source.number == number)
        {
            source.rest.clear();
        }
    }

    /// Takes a part of the time out.
    pub fn take_out(&mut self, number: i32, from: i64, to: i64) {
        self.change(|content, movie, sources| {
            let Some(source) = sources.iter().find(|source| source.number == number) else {
                return;
            };
            for own in &source.tracks {
                if own.has_pictures {
                    if let Some(pictures) = &mut movie.pictures {
                        ranges::take_out(&mut pictures.track, from, to);
                        pictures.sort();
                    }
                } else if let Some(track) = &mut movie.sound {
                    ranges::take_out(track, from, to);
                }
            }
            let pictures = movie
                .pictures
                .iter()
                .flat_map(|pictures| &pictures.track.pieces);
            let sound = movie.sound.iter().flat_map(|track| &track.pieces);
            let all = pictures.chain(sound);
            content
                .bytes
                .keep_only(all.map(|piece| (piece.place, piece.length)));
        });
    }

    /// What there is from a source, in microseconds.
    pub fn ranges(&mut self, number: i32) -> Ranges {
        let mut content = self.file.content.lock();
        let source = self.sources.iter().find(|source| source.number == number);
        let movie = movie_of(&mut self.movie, &mut content.guide);
        let Some((source, movie)) = source.zip(movie) else {
            return Ranges::new();
        };
        let all = source
            .tracks
            .iter()
            .filter_map(|own| match own.has_pictures {
                true => movie.pictures.as_ref().map(Pictures::ranges),
                false => movie.sound.as_ref().map(ranges::of),
            });
        all.reduce(|one, two| ranges::in_both(&one, &two))
            .unwrap_or_default()
    }

    /// Is there no room for more?
    pub fn is_full(&self) -> bool {
        self.file.content.lock().bytes.room() >= MOST
    }

    /// How long it is in milliseconds, if anyone has said that.
    pub fn time(&mut self) -> Option<u64> {
        let mut content = self.file.content.lock();
        let is_known = self.sources.iter().any(|source| !source.tracks.is_empty());
        let movie = movie_of(&mut self.movie, &mut content.guide)?;
        (is_known || movie.time != ENDLESS).then_some(movie.time)
    }

    pub fn set_time(&mut self, time: u64) {
        self.change(|_, movie, _| movie.time = time);
    }

    /// Nothing more comes, or something does after all.
    pub fn set_end(&mut self, has_ended: bool) {
        if self.has_ended == has_ended {
            return;
        }
        self.has_ended = has_ended;
        self.change(|content, _, _| {
            content.state = if has_ended {
                State::Whole
            } else {
                State::Loading
            };
        });
    }

    /// It will never be a film.
    pub fn fail(&mut self) {
        let mut content = self.file.content.lock();
        content.state = State::Failed("a part of it is damaged".to_string());
        content.guide = Guide::Nothing;
        drop(content);
        self.movie = None;
        self.file.tell();
    }
}

impl Source {
    /// Reads all boxes that are whole.
    fn read(
        &mut self,
        content: &mut Content,
        movie: &mut Movie,
        mut wish: Wish,
    ) -> Result<Option<(i64, i64)>, &'static str> {
        let rest = core::mem::take(&mut self.rest);
        let (mut at, mut done) = (0, 0);
        // Where the pieces are comes before the pieces.
        let mut guide: Option<(usize, usize, usize)> = None;
        let mut new: Option<(i64, i64)> = None;
        while let Some(found) = Box::read(&rest[at..]) {
            let length = found.length.ok_or("a part does not say how long it is")?;
            if !KINDS.contains(&found.kind) || length as usize > LARGEST {
                return Err("this is no MP4 file");
            }
            let end = at
                .checked_add(length as usize)
                .ok_or("a part is too long")?;
            if end > rest.len() {
                break;
            }
            let inside = at + found.start as usize..end;
            match &found.kind {
                b"moov" => self.start(&rest[inside], movie)?,
                b"moof" => guide = Some((at, inside.start, end)),
                b"mdat" => {
                    if let Some((start, from, until)) = guide.take() {
                        let place = content.bytes.len() as u64;
                        if !content.bytes.add(&rest[start..end]) {
                            return Err("there is not enough memory");
                        }
                        let part = self.put(&rest[from..until], place, movie, &mut wish);
                        new = match (new, part) {
                            (Some(old), Some(part)) => Some((old.0.min(part.0), old.1.max(part.1))),
                            (old, part) => old.or(part),
                        };
                    }
                }
                _ => {}
            }
            at = end;
            if guide.is_none() {
                done = at;
            }
        }
        self.rest = rest;
        self.rest.drain(..done);
        Ok(new)
    }

    /// Reads what kinds of things will come.
    fn start(&mut self, data: &[u8], movie: &mut Movie) -> Result<(), &'static str> {
        let (time, _) = mp4::length(data);
        let mut tracks = Vec::new();
        for track in mp4::read(data) {
            let has_pictures = match track.kind {
                Kind::H264 => true,
                Kind::Aac | Kind::Mp3 => false,
                Kind::OtherPictures | Kind::OtherSound => return Err("this kind cannot play here"),
            };
            if tracks
                .iter()
                .any(|own: &Own| own.has_pictures == has_pictures)
            {
                continue;
            }
            let format = track.formats[0].clone();
            let format = if has_pictures {
                let pictures = &mut movie.pictures;
                let new = || Pictures::new(Track::empty(track.kind, STEPS as u32));
                format_in(&mut pictures.get_or_insert_with(new).track, format)
            } else {
                let new = || Track::empty(track.kind, STEPS as u32);
                format_in(movie.sound.get_or_insert_with(new), format)
            };
            tracks.push(Own {
                track,
                format,
                has_pictures,
            });
        }
        if tracks.is_empty() {
            return Err("there is nothing to play in it");
        }
        self.tracks = tracks;
        if movie.time == ENDLESS
            && let Some(time) = time
        {
            movie.time = time;
        }
        Ok(())
    }

    /// Adds the pieces of a part. Returns their times.
    fn put(
        &mut self,
        data: &[u8],
        place: u64,
        movie: &mut Movie,
        wish: &mut Wish,
    ) -> Option<(i64, i64)> {
        let mut all = Vec::new();
        for own in &mut self.tracks {
            let track = &mut own.track;
            let mut pieces = parts::read(data, place, track);
            // The next part can go on where this one ends.
            track.pieces.clear();
            track.pieces.extend(pieces.last());
            let rate = i128::from(track.rate);
            let change = |time: i64| (i128::from(time) * i128::from(STEPS)).div_euclid(rate) as i64;
            for piece in &mut pieces {
                let end = change(piece.time.saturating_add(piece.steps.into()));
                piece.time = change(piece.time);
                piece.steps = (end - piece.time).clamp(0, STEPS) as u32;
                piece.format = own.format;
            }
            all.push((own.has_pictures, pieces));
        }
        if let Some(start) = wish.start.take() {
            let times = all.iter().flat_map(|(_, pieces)| pieces);
            wish.offset = start - times.map(|piece| piece.time).min()?;
        }
        let mut new: Option<(i64, i64)> = None;
        for (has_pictures, mut pieces) in all {
            for piece in &mut pieces {
                piece.time = piece.time.saturating_add(wish.offset);
            }
            let end = |piece: &Piece| piece.time.saturating_add(piece.steps.into());
            let (from, to) = wish.window;
            pieces.retain(|piece| piece.time >= from && end(piece) <= to.saturating_add(1000));
            for piece in &pieces {
                let old = new.unwrap_or((piece.time, piece.time));
                new = Some((old.0.min(piece.time), old.1.max(end(piece))));
            }
            if !has_pictures {
                if let Some(track) = &mut movie.sound {
                    ranges::put(track, pieces);
                }
            } else if let Some(pictures) = &mut movie.pictures {
                ranges::put(&mut pictures.track, pieces);
                pictures.sort();
            }
        }
        new
    }
}

/// The number of a format in a track, which can be new there.
fn format_in(track: &mut Track, format: Format) -> u16 {
    let known = track.formats.iter().position(|known| *known == format);
    let place = known.unwrap_or_else(|| {
        track.formats.push(format);
        track.formats.len() - 1
    });
    place as u16
}
