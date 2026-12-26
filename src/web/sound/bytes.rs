//! A file while it is on its way.

use alloc::vec::Vec;

/// Memory comes in pieces of this size, so that nothing has to move when there is more.
const PIECE: usize = 256 << 10;

#[derive(Default)]
pub struct Bytes {
    pieces: Vec<Vec<u8>>,
    length: usize,
}

impl Bytes {
    pub fn len(&self) -> usize {
        self.length
    }

    /// Returns whether there was enough memory.
    pub fn add(&mut self, mut data: &[u8]) -> bool {
        while !data.is_empty() {
            if self.length == self.pieces.len() * PIECE {
                let mut piece = Vec::new();
                if self.pieces.try_reserve(1).is_err() || piece.try_reserve_exact(PIECE).is_err() {
                    return false;
                }
                self.pieces.push(piece);
            }
            let Some(piece) = self.pieces.last_mut() else {
                return false;
            };
            let (now, later) = data.split_at(data.len().min(PIECE - piece.len()));
            piece.extend_from_slice(now);
            self.length += now.len();
            data = later;
        }
        true
    }

    /// How much memory it needs.
    pub fn room(&self) -> usize {
        self.pieces.iter().filter(|piece| !piece.is_empty()).count() * PIECE
    }

    /// Gives back the memory of everything but some places, which have a start and a length.
    pub fn keep_only(&mut self, places: impl Iterator<Item = (u64, u32)>) {
        let mut is_needed = alloc::vec![false; self.pieces.len()];
        for (place, length) in places {
            let end = place as usize + length as usize;
            for piece in place as usize / PIECE..end.div_ceil(PIECE) {
                if let Some(is_needed) = is_needed.get_mut(piece) {
                    *is_needed = true;
                }
            }
        }
        // The last one is where the next bytes go.
        let count = self.pieces.len().saturating_sub(1);
        for (piece, is_needed) in self.pieces.iter_mut().take(count).zip(is_needed) {
            if !is_needed {
                *piece = Vec::new();
            }
        }
    }

    /// Copies what is at a place. Returns how much there was.
    pub fn read(&self, mut place: usize, to: &mut [u8]) -> usize {
        let mut done = 0;
        while done < to.len() {
            let Some(from) = self
                .pieces
                .get(place / PIECE)
                .and_then(|piece| piece.get(place % PIECE..))
            else {
                break;
            };
            let count = from.len().min(to.len() - done);
            if count == 0 {
                break;
            }
            to[done..done + count].copy_from_slice(&from[..count]);
            (place, done) = (place + count, done + count);
        }
        done
    }

    /// Some bytes, if all of them are there.
    pub fn get<const COUNT: usize>(&self, place: usize) -> Option<[u8; COUNT]> {
        let mut bytes = [0; COUNT];
        (self.read(place, &mut bytes) == COUNT).then_some(bytes)
    }
}
