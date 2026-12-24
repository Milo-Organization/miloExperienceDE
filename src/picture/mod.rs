//! Photos: reading them and making them fit the screen.

use alloc::vec::Vec;

mod colors;
mod huffman;
mod idct;
pub mod jpeg;
pub mod scale;
mod scan;

/// More than this many pixels, and a picture is not taken.
pub const MOST_PIXELS: u64 = 40_000_000;

/// A picture in memory, row after row, as 0x00RRGGBB.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

/// A vector of this many copies, or an error when there is not enough memory,
/// because a program that stops is worse than a missing photo.
pub fn filled<T: Clone>(value: T, count: usize) -> Result<Vec<T>, &'static str> {
    let mut list = Vec::new();
    list.try_reserve_exact(count)
        .map_err(|_| "not enough memory")?;
    list.resize(count, value);
    Ok(list)
}
