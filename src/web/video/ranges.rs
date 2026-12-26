//! Which parts of the time there are of a stream, and how pieces come and go. All times
//! here are in microseconds.

use super::mp4::{Kind, Piece, Track};
use alloc::vec::Vec;

/// Parts of the time, in order, from their start until their end.
pub type Ranges = Vec<(i64, i64)>;

/// Nobody notices holes that are not longer than this.
const HOLE: i64 = 100_000;

fn end(piece: &Piece) -> i64 {
    piece.time.saturating_add(i64::from(piece.steps))
}

/// Puts pieces together that follow each other. They have to be in order.
pub fn join<'a>(pieces: impl Iterator<Item = &'a Piece>) -> Ranges {
    let mut ranges = Ranges::new();
    for piece in pieces {
        match ranges.last_mut() {
            Some(last) if piece.time <= last.1.saturating_add(HOLE) => {
                last.1 = last.1.max(end(piece));
            }
            _ => ranges.push((piece.time, end(piece))),
        }
    }
    ranges
}

/// What there is of the sound, where pieces are always in order.
pub fn of(track: &Track) -> Ranges {
    join(track.pieces.iter())
}

/// The parts that are in both.
pub fn in_both(one: &Ranges, two: &Ranges) -> Ranges {
    let mut both = Ranges::new();
    let (mut a, mut b) = (0, 0);
    while let (Some(first), Some(second)) = (one.get(a), two.get(b)) {
        let part = (first.0.max(second.0), first.1.min(second.1));
        if part.0 < part.1 {
            both.push(part);
        }
        if first.1 < second.1 {
            a += 1;
        } else {
            b += 1;
        }
    }
    both
}

/// Takes the pieces out that start in some part of the time, and those that need them.
pub fn take_out(track: &mut Track, from: i64, to: i64) {
    let has_pictures = track.kind == Kind::H264;
    let before = track.pieces.len();
    // Pictures need those before them, back to one where decoding can start.
    let mut is_broken = false;
    track.pieces.retain(|piece| {
        if (from..to).contains(&piece.time) {
            is_broken = has_pictures;
            return false;
        }
        is_broken &= !piece.is_start;
        !is_broken
    });
    if track.pieces.len() != before {
        track.version += 1;
    }
}

/// Adds pieces that belong together. What was there before at the same time goes.
pub fn put(track: &mut Track, mut new: Vec<Piece>) {
    let Some(first) = new.iter().map(|piece| piece.time).min() else {
        return;
    };
    let last = new.iter().map(end).max().unwrap_or(first);
    // Times are not always exact, so half a step does not count.
    let half = i64::from(new[0].steps / 2);
    take_out(track, first - half, (last - half).max(first + 1));
    let is_later = |piece: &Piece| piece.time >= first;
    let place = track.pieces.iter().position(is_later);
    let place = place.unwrap_or(track.pieces.len());
    if track.kind == Kind::H264 {
        // Without a start, they only make sense right after others.
        let before = track.pieces[..place].iter().rev().take(32).map(end).max();
        if before.is_none_or(|before| first > before.saturating_add(HOLE)) {
            let start = new.iter().position(|piece| piece.is_start);
            new.drain(..start.unwrap_or(new.len()));
        }
    }
    if place < track.pieces.len() && !new.is_empty() {
        track.version += 1;
    }
    track.pieces.splice(place..place, new);
}
