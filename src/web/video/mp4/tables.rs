//! Reads the tables that say where the pieces of a track are.

use super::{MOST_PIECES, Piece, find, long, number};
use alloc::vec::Vec;

/// How far to shift the times of a track, as its start can be left out.
pub fn shift(list: &[u8], rate: u32, film_steps: u32) -> Option<i64> {
    let is_long = list.first() == Some(&1);
    let count = number(list, 4)? as usize;
    let mut wait = 0;
    for at in 0..count {
        let (length, start) = if is_long {
            let at = 8 + at * 20;
            (long(list, at)?, long(list, at + 8)? as i64)
        } else {
            let at = 8 + at * 12;
            let start = number(list, at + 4)? as i32;
            (u64::from(number(list, at)?), i64::from(start))
        };
        if start >= 0 {
            return Some(wait - start);
        }
        // Nothing for a while.
        let steps = u128::from(length) * u128::from(rate) / u128::from(film_steps.max(1));
        wait += i64::try_from(steps).ok()?;
    }
    None
}

/// A table with rows of numbers after a count.
fn rows<const COLUMNS: usize>(
    table: &[u8],
    kind: &[u8; 4],
) -> impl Iterator<Item = [u32; COLUMNS]> {
    let data = find(table, &[kind]).unwrap_or(&[]);
    let count = number(data, 4).unwrap_or(0) as usize;
    let rows = data
        .get(8..)
        .unwrap_or(&[])
        .chunks_exact(4 * COLUMNS)
        .take(count);
    rows.map(|row| core::array::from_fn(|at| number(row, at * 4).unwrap_or(0)))
}

/// Puts the tables of a track together.
pub fn pieces(table: &[u8]) -> Option<Vec<Piece>> {
    let lengths = find(table, &[b"stsz"])?;
    let (same, count) = (number(lengths, 4)?, number(lengths, 8)? as usize);
    let count = count.min(MOST_PIECES);
    let lengths = |at: usize| match same {
        0 => number(lengths, 12 + at * 4),
        _ => Some(same),
    };

    let mut pieces = Vec::new();
    // Pieces are in groups, and only groups have a place.
    let mut groups = rows::<3>(table, b"stsc").peekable();
    let mut in_group = groups.next().map_or(0, |group| group[1]);
    let short = rows::<1>(table, b"stco").map(|[place]| u64::from(place));
    let far = rows::<2>(table, b"co64").map(|[high, low]| u64::from(high) << 32 | u64::from(low));
    'all: for (group, mut place) in (1..).zip(short.chain(far)) {
        if let Some(next) = groups.next_if(|next| next[0] == group) {
            in_group = next[1];
        }
        for _ in 0..in_group {
            if pieces.len() == count {
                break 'all;
            }
            let Some(length) = lengths(pieces.len()) else {
                break 'all;
            };
            pieces.push(Piece {
                place,
                length,
                time: 0,
                steps: 0,
                format: 0,
                is_start: true,
            });
            place += u64::from(length);
        }
    }

    let mut time = 0;
    let mut at = 0;
    for [count, step] in rows::<2>(table, b"stts") {
        for piece in pieces.iter_mut().skip(at).take(count as usize) {
            (piece.time, piece.steps) = (time, step);
            time += i64::from(step);
        }
        at = at.saturating_add(count as usize);
    }
    // Pictures can be seen in another order.
    let mut at = 0;
    for [count, late] in rows::<2>(table, b"ctts") {
        for piece in pieces.iter_mut().skip(at).take(count as usize) {
            piece.time += i64::from(late as i32);
        }
        at = at.saturating_add(count as usize);
    }
    if find(table, &[b"stss"]).is_some() {
        pieces.iter_mut().for_each(|piece| piece.is_start = false);
        for [at] in rows::<1>(table, b"stss") {
            if let Some(piece) = pieces.get_mut((at as usize).wrapping_sub(1)) {
                piece.is_start = true;
            }
        }
    }
    Some(pieces)
}
