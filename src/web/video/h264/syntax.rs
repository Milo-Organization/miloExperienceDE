//! The two ways in which blocks are written have the same meaning. This is what both do.

use super::header::Kind;
use super::work::Spot;

/// What the numbers of a block are for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// The averages of a block that is guessed as a whole.
    Averages,
    /// What else there is for such a block.
    Details,
    Small,
    ColorAverages,
    ColorDetails,
    Wide,
}

/// A list of numbers that is wanted.
pub struct Request {
    pub group: Group,
    /// How many there can be.
    pub count: usize,
    /// How many the blocks at the left and above have, if they are there.
    pub near: [Option<u8>; 2],
    pub is_own: bool,
}

pub trait Syntax {
    const IS_ARITHMETIC: bool;

    /// Is the next large block left out?
    fn is_skipped(&mut self, spot: &Spot, kind: Kind) -> bool;
    /// Was this the last one?
    fn is_end(&mut self) -> bool;
    /// The number for what kind of block it is. That depends on the slice.
    fn kind(&mut self, spot: &Spot, kind: Kind) -> u32;
    /// The same for a quarter.
    fn part(&mut self, kind: Kind) -> u32;
    fn is_wide(&mut self, spot: &Spot) -> bool;
    /// How to guess a block, if that is not as expected. The expected one is left out.
    fn own_mode(&mut self) -> Option<i8>;
    fn color_mode(&mut self, spot: &Spot) -> u8;
    /// Which picture of a list it is. `near` is whether those around want another than the
    /// first one.
    fn choice(&mut self, near: [bool; 2], count: usize) -> usize;
    /// How far a movement is from the guess. `near` is how far it was around.
    fn difference(&mut self, near: [u32; 2]) -> [i32; 2];
    /// Which parts have numbers.
    fn coded(&mut self, spot: &Spot, is_own: bool) -> u8;
    /// The change of the quantizer.
    fn quant(&mut self) -> i32;
    /// Says that there is no change.
    fn no_quant(&mut self);
    /// Reads numbers, and gives each one with its place. Returns how many there are.
    fn numbers(&mut self, request: &Request, put: impl FnMut(usize, i32)) -> u8;
    /// Reads pixels as they are.
    fn raw(&mut self, pixels: &mut [u8]);
    /// Has it read more than there is?
    fn is_over(&self) -> bool;
}
