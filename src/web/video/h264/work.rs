//! What is known about a picture while it is being read.

use super::frame::Frame;
use alloc::vec;
use alloc::vec::Vec;

/// About one large block, which has 16 by 16 pixels.
#[derive(Clone, Copy, Default)]
pub struct Info {
    /// The number of its slice, or zero if it is not there yet.
    pub slice: u16,
    /// It stands for itself, and does not come from another picture.
    pub is_own: bool,
    /// It is guessed as a whole, or not guessed at all.
    pub is_large: bool,
    pub is_skipped: bool,
    /// Its movement is taken from around it.
    pub is_direct: bool,
    /// Its small blocks have 8 by 8 pixels.
    pub is_wide: bool,
    /// How its colors are guessed.
    pub color_mode: u8,
    /// Which parts have numbers: four bits for the quarters, and then how much there is
    /// for the colors.
    pub coded: u8,
    /// Which averages are there: light, and both colors.
    pub averages: u8,
    pub quant: i8,
    /// Which blocks of four pixels have numbers.
    pub filled: u16,
}

/// Where a large block is, and what is around it in the same slice.
#[derive(Clone, Copy)]
pub struct Spot {
    pub x: usize,
    pub y: usize,
    pub left: Option<Info>,
    pub top: Option<Info>,
    pub corner: Option<Info>,
    pub right: Option<Info>,
}

pub struct Work {
    /// Both in large blocks.
    pub width: usize,
    pub height: usize,
    pub frame: Frame,
    pub infos: Vec<Info>,
    /// How many numbers each block of four pixels has, for light and both colors.
    pub counts: [Vec<u8>; 3],
    /// How each block of four pixels was guessed, or less than zero for nothing.
    pub modes: Vec<i8>,
    /// How far each movement was from the guess, for both lists.
    pub differences: [Vec<[u8; 2]>; 2],
    /// Which blocks of eight pixels said that they want another than the first picture.
    pub chosen: [Vec<bool>; 2],
}

impl Work {
    pub fn new(width: usize, height: usize) -> Self {
        let count = width * height;
        Self {
            width,
            height,
            frame: Frame::new(0, 0),
            infos: vec![Info::default(); count],
            counts: [16, 4, 4].map(|blocks| vec![0; blocks * count]),
            modes: vec![2; 16 * count],
            differences: [0; 2].map(|_| vec![[0; 2]; 16 * count]),
            chosen: [0; 2].map(|_| vec![false; 4 * count]),
        }
    }

    /// Starts with another picture.
    pub fn start(&mut self, frame: Frame) {
        self.frame = frame;
        self.infos.fill(Info::default());
        self.counts.iter_mut().for_each(|counts| counts.fill(0));
        self.modes.fill(2);
        for list in 0..2 {
            self.differences[list].fill([0; 2]);
            self.chosen[list].fill(false);
        }
    }

    pub fn spot(&self, index: usize, slice: u16) -> Spot {
        let (x, y) = (index % self.width, index / self.width);
        let info = |is_inside: bool, back: usize| {
            let info = is_inside.then(|| self.infos[index - back]);
            info.filter(|info| info.slice == slice)
        };
        Spot {
            x,
            y,
            left: info(x > 0, 1),
            top: info(y > 0, self.width),
            corner: info(x > 0 && y > 0, self.width + 1),
            right: info(x + 1 < self.width && y > 0, self.width - 1),
        }
    }
}

/// The place of a block of four pixels in the order in which they are written.
pub const TURNS: [[u8; 4]; 4] = [[0, 1, 4, 5], [2, 3, 6, 7], [8, 9, 12, 13], [10, 11, 14, 15]];

/// The other way around: where each one is.
pub const PLACES: [(usize, usize); 16] = [
    (0, 0),
    (1, 0),
    (0, 1),
    (1, 1),
    (2, 0),
    (3, 0),
    (2, 1),
    (3, 1),
    (0, 2),
    (1, 2),
    (0, 3),
    (1, 3),
    (2, 2),
    (3, 2),
    (2, 3),
    (3, 3),
];
