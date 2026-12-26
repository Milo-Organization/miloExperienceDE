//! Reads files that come in parts. Each part says itself where its pieces are.

use super::{MOST_PIECES, Piece, Track, boxes, find, long, number};
use alloc::vec::Vec;

/// What counts for pieces that do not say it themselves.
#[derive(Clone, Copy, Default)]
pub struct Usual {
    steps: u32,
    length: u32,
    flags: u32,
}

/// Decoding cannot start at a piece with this flag.
const IN_BETWEEN: u32 = 0x1_0000;

/// Finds that for a track, in what comes before all parts.
pub fn usual(data: &[u8], id: u32) -> Usual {
    let all = find(data, &[b"mvex"]).unwrap_or(&[]);
    let mut own = boxes(all).filter(|found| found.0 == *b"trex");
    let own = own.find(|found| number(found.1, 4) == Some(id));
    let get = |at: usize| own.and_then(|found| number(found.1, at)).unwrap_or(0);
    Usual {
        steps: get(12),
        length: get(16),
        flags: get(20),
    }
}

/// Numbers one after the other.
struct Numbers<'a>(&'a [u8]);

impl Numbers<'_> {
    fn next(&mut self) -> Option<u32> {
        let value = number(self.0, 0)?;
        self.0 = &self.0[4..];
        Some(value)
    }

    /// Reads one if it is there.
    fn next_if(&mut self, is_there: bool, other: u32) -> Option<u32> {
        if is_there { self.next() } else { Some(other) }
    }
}

/// The pieces of one track in a part. Its name is "moof", and it starts at `place`.
/// Their times have the steps of the track.
pub fn read(data: &[u8], place: u64, track: &Track) -> Vec<Piece> {
    let mut pieces = Vec::new();
    // What says nothing about its place follows the one before.
    let mut end = place;
    for (_, part) in boxes(data).filter(|found| found.0 == *b"traf") {
        if part_of(part, place, &mut end, track, &mut pieces).is_none() {
            break;
        }
    }
    pieces
}

fn part_of(
    part: &[u8],
    moof: u64,
    end: &mut u64,
    track: &Track,
    pieces: &mut Vec<Piece>,
) -> Option<()> {
    let head = find(part, &[b"tfhd"])?;
    let (flags, is_own) = (number(head, 0)?, number(head, 4)? == track.id);
    let has = |flag: u32| flags & flag != 0;
    let mut start = if has(0x2_0000) { moof } else { *end };
    let mut rest = Numbers(head.get(8..)?);
    if has(1) {
        start = u64::from(rest.next()?) << 32 | u64::from(rest.next()?);
    }
    rest.next_if(has(2), 0)?;
    let usual = Usual {
        steps: rest.next_if(has(8), track.usual.steps)?,
        length: rest.next_if(has(0x10), track.usual.length)?,
        flags: rest.next_if(has(0x20), track.usual.flags)?,
    };
    let mut time = match find(part, &[b"tfdt"]) {
        Some(time) if time.first() == Some(&1) => long(time, 4)? as i64,
        Some(time) => i64::from(number(time, 4)?),
        // It goes on where the last one ended.
        None => {
            let last = pieces.last().or(track.pieces.last());
            last.map_or(0, |last| last.time - track.shift + i64::from(last.steps))
        }
    };
    let mut place = start;
    for (_, run) in boxes(part).filter(|found| found.0 == *b"trun") {
        let flags = number(run, 0)?;
        let has = |flag: u32| flags & flag != 0;
        let count = number(run, 4)? as usize;
        let mut rest = Numbers(run.get(8..)?);
        if has(1) {
            let from = rest.next()? as i32;
            place = start.checked_add_signed(from.into())?;
        }
        let mut first = if has(4) { Some(rest.next()?) } else { None };
        for _ in 0..count.min(MOST_PIECES) {
            let steps = rest.next_if(has(0x100), usual.steps)?;
            let length = rest.next_if(has(0x200), usual.length)?;
            let own = rest.next_if(has(0x400), first.unwrap_or(usual.flags))?;
            first = None;
            let late = rest.next_if(has(0x800), 0)? as i32;
            // Something damaged could say that there are more than there is memory for.
            if is_own && pieces.len() < MOST_PIECES {
                pieces.push(Piece {
                    place,
                    length,
                    time: time
                        .saturating_add(i64::from(late))
                        .saturating_add(track.shift),
                    steps,
                    format: 0,
                    is_start: own & IN_BETWEEN == 0,
                });
            }
            place = place.checked_add(length.into())?;
            time = time.checked_add(steps.into())?;
        }
    }
    *end = place;
    Some(())
}
