//! Reads MP4 files: where the pictures and the sound are, and when it is their turn.

mod format;
pub mod parts;
mod tables;

use alloc::vec::Vec;
use parts::Usual;

/// Something damaged could want more than there is memory for.
const MOST_PIECES: usize = 4_000_000;

/// A box says what it is and how long it is, and most have other boxes inside.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Box {
    pub kind: [u8; 4],
    /// How long its start is, and all of it. Nothing if it goes until the end.
    pub start: u64,
    pub length: Option<u64>,
}

impl Box {
    /// Reads the start of a box. That needs up to 16 bytes.
    pub fn read(data: &[u8]) -> Option<Self> {
        let length = number(data, 0)?;
        let kind = data.get(4..8)?.try_into().ok()?;
        let (start, length) = match length {
            0 => (8, None),
            1 => {
                let high = u64::from(number(data, 8)?);
                (16, Some(high << 32 | u64::from(number(data, 12)?)))
            }
            _ => (8, Some(u64::from(length))),
        };
        // Shorter than its start cannot be.
        let length = length.map(|length| length.max(start));
        Some(Self {
            kind,
            start,
            length,
        })
    }
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

fn long(data: &[u8], at: usize) -> Option<u64> {
    let bytes = data.get(at..at.checked_add(8)?)?;
    Some(u64::from_be_bytes(bytes.try_into().ok()?))
}

/// The boxes in some data.
fn boxes(mut data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    core::iter::from_fn(move || {
        let found = Box::read(data)?;
        let length = found.length.map_or(data.len(), |length| length as usize);
        let length = length.min(data.len());
        let inside = data.get(found.start as usize..length)?;
        data = &data[length..];
        Some((found.kind, inside))
    })
}

fn find<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, &&kind| {
        let mut all = boxes(data);
        all.find(|found| found.0 == kind).map(|found| found.1)
    })
}

/// A picture, or a short piece of sound. Its place is its name as well, as there is never
/// another one there.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    /// Where it is in the file.
    pub place: u64,
    pub length: u32,
    /// When it is its turn, in the steps of the track.
    pub time: i64,
    /// How many steps it is there for.
    pub steps: u32,
    /// Which of the formats of the track it has.
    pub format: u16,
    /// Can decoding start here?
    pub is_start: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    H264,
    Aac,
    Mp3,
    /// Pictures or sound that nobody can decode here.
    OtherPictures,
    OtherSound,
}

/// What a decoder needs to know before the first piece.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Format {
    pub setup: Vec<u8>,
    /// The size of the pictures, as they should be seen.
    pub size: (u32, u32),
}

pub struct Track {
    pub kind: Kind,
    /// What the file calls it.
    id: u32,
    /// How many steps a second has.
    pub rate: u32,
    /// There is at least one.
    pub formats: Vec<Format>,
    pub pieces: Vec<Piece>,
    /// Goes up when pieces change that were there already, so that others look again.
    pub version: u32,
    /// How far times move, because the start of the track can be left out.
    shift: i64,
    /// What counts for parts that do not say it themselves.
    usual: Usual,
}

impl Track {
    /// One without pieces, and without a format so far.
    pub fn empty(kind: Kind, rate: u32) -> Self {
        Self {
            kind,
            id: 0,
            rate,
            formats: Vec::new(),
            pieces: Vec::new(),
            version: 0,
            shift: 0,
            usual: Usual::default(),
        }
    }
}

/// Reads the box that says where everything is. Its name is "moov".
pub fn read(data: &[u8]) -> Vec<Track> {
    let steps = find(data, &[b"mvhd"]).and_then(|head| {
        let at = if head.first() == Some(&1) { 20 } else { 12 };
        number(head, at)
    });
    let tracks = boxes(data).filter(|found| found.0 == *b"trak");
    let mut tracks: Vec<Track> = tracks
        .filter_map(|found| track(found.1, steps.unwrap_or(1000)))
        .collect();
    for track in &mut tracks {
        track.usual = parts::usual(data, track.id);
    }
    tracks
}

/// How long all of it is in milliseconds, if it says so, and whether it comes in parts.
pub fn length(data: &[u8]) -> (Option<u64>, bool) {
    let parts = find(data, &[b"mvex"]);
    let head = find(data, &[b"mvhd"]).unwrap_or(&[]);
    let is_long = head.first() == Some(&1);
    let steps = number(head, if is_long { 20 } else { 12 });
    let from = |data: &[u8], at: usize, is_long: bool| match is_long {
        true => long(data, at).filter(|&length| length != u64::MAX),
        false => number(data, at).filter(|&n| n != u32::MAX).map(u64::from),
    };
    let own = from(head, if is_long { 24 } else { 16 }, is_long);
    let later = parts.and_then(|parts| find(parts, &[b"mehd"]));
    let later = later.and_then(|head| from(head, 4, head.first() == Some(&1)));
    let length = later.or(own).filter(|&length| length > 0);
    let time = length.zip(steps.filter(|&steps| steps > 0));
    let time = time.map(|(length, steps)| length.saturating_mul(1000) / u64::from(steps));
    (time, parts.is_some())
}

fn track(data: &[u8], film_steps: u32) -> Option<Track> {
    let head = find(data, &[b"mdia", b"mdhd"])?;
    let rate = number(head, if head.first() == Some(&1) { 20 } else { 12 })?;
    let handler = find(data, &[b"mdia", b"hdlr"])?.get(8..12)?;
    let table = find(data, &[b"mdia", b"minf", b"stbl"])?;
    // One format is enough. Files with more of them are very rare.
    let formats = find(table, &[b"stsd"])?.get(8..)?;
    let (name, format) = boxes(formats).next()?;
    let (kind, setup) = match handler {
        b"vide" => match &name {
            b"avc1" | b"avc3" => (Kind::H264, find(format.get(78..)?, &[b"avcC"])?.to_vec()),
            _ => (Kind::OtherPictures, Vec::new()),
        },
        b"soun" => format::sound(&name, format).unwrap_or((Kind::OtherSound, Vec::new())),
        _ => return None,
    };
    let head = find(data, &[b"tkhd"])?;
    let is_long = head.first() == Some(&1);
    let at = if is_long { 88 } else { 76 };
    let size = (number(head, at)? >> 16, number(head, at + 4)? >> 16);
    let mut pieces = tables::pieces(table)?;
    let shift = find(data, &[b"edts", b"elst"]);
    let shift = shift.and_then(|list| tables::shift(list, rate, film_steps));
    let shift = shift.unwrap_or(0);
    for piece in &mut pieces {
        piece.time += shift;
    }
    (rate > 0).then_some(Track {
        kind,
        rate,
        id: number(head, if is_long { 20 } else { 12 })?,
        formats: Vec::from([Format { setup, size }]),
        pieces,
        version: 0,
        shift,
        usual: Usual::default(),
    })
}
