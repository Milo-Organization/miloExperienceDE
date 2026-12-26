//! A picture of a film, with what later pictures want to know about it.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

/// How far something moved, in quarters of a pixel.
pub type Move = [i16; 2];

/// Nothing comes from another picture there.
pub const NONE: i8 = -1;

/// One kind of color. There is light, and there are two for the colors, which have half
/// the size.
pub struct Plane {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Plane {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![128; width * height],
        }
    }
}

pub struct Frame {
    /// Every picture has another number, and zero stands for none.
    pub id: u32,
    pub planes: [Plane; 3],
    /// When it is its turn, compared with others.
    pub order: i32,
    /// For both lists, by blocks of four pixels.
    pub moves: [Vec<Move>; 2],
    /// Which picture of the list it was, by blocks of eight pixels, and the number of
    /// that picture.
    pub choices: [Vec<i8>; 2],
    pub sources: [Vec<u32>; 2],
}

impl Frame {
    /// The size is in blocks of 16.
    pub fn new(width: usize, height: usize) -> Self {
        let count = width * height;
        Self {
            id: 0,
            planes: [16, 8, 8].map(|size| Plane::new(width * size, height * size)),
            order: 0,
            moves: [0; 2].map(|_| vec![[0; 2]; 16 * count]),
            choices: [0; 2].map(|_| vec![NONE; 4 * count]),
            sources: [0; 2].map(|_| vec![0; 4 * count]),
        }
    }

    /// Makes it ready for another picture.
    fn clear(&mut self) {
        for list in 0..2 {
            self.choices[list].fill(NONE);
            self.sources[list].fill(0);
        }
    }
}

/// Old frames, so that their memory gets used again.
#[derive(Default)]
pub struct Pool {
    old: Vec<Arc<Frame>>,
    next: u32,
}

impl Pool {
    pub fn take(&mut self, width: usize, height: usize) -> Frame {
        let size = (width * 16, height * 16);
        let is_fine = |frame: &Arc<Frame>| {
            Arc::strong_count(frame) == 1 && (frame.planes[0].width, frame.planes[0].height) == size
        };
        let old = self.old.iter().position(is_fine);
        let old = old.and_then(|at| Arc::try_unwrap(self.old.swap_remove(at)).ok());
        let mut frame = match old {
            Some(mut frame) => {
                frame.clear();
                frame
            }
            None => Frame::new(width, height),
        };
        self.next += 1;
        frame.id = self.next;
        frame
    }

    /// Remembers a frame. Its memory is free again when nobody else needs it.
    pub fn give(&mut self, frame: &Arc<Frame>) {
        // Those of another size will not come back.
        let size = frame.planes[0].data.len();
        self.old.retain(|old| old.planes[0].data.len() == size);
        self.old.push(frame.clone());
    }
}
