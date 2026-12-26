//! What is the same for many pictures: how large they are, and how they are written.

use super::bits::Bits;
use super::transform::{WIDE_ZIGZAG, ZIGZAG};
use alloc::vec::Vec;

/// Weights that make small details less exact, in the order of the zigzag.
pub type Scales = ([[u8; 16]; 6], [[u8; 64]; 2]);

const FINE: [[u8; 16]; 2] = [
    [
        6, 13, 13, 20, 20, 20, 28, 28, 28, 28, 32, 32, 32, 37, 37, 42,
    ],
    [
        10, 14, 14, 20, 20, 20, 24, 24, 24, 24, 27, 27, 27, 30, 30, 34,
    ],
];
#[rustfmt::skip]
const FINE_WIDE: [[u8; 64]; 2] = [
    [
        6, 10, 10, 13, 11, 13, 16, 16, 16, 16, 18, 18, 18, 18, 18, 23, 23, 23, 23, 23, 23, 25,
        25, 25, 25, 25, 25, 25, 27, 27, 27, 27, 27, 27, 27, 27, 29, 29, 29, 29, 29, 29, 29, 31,
        31, 31, 31, 31, 31, 33, 33, 33, 33, 33, 36, 36, 36, 36, 38, 38, 38, 40, 40, 42,
    ],
    [
        9, 13, 13, 15, 13, 15, 17, 17, 17, 17, 19, 19, 19, 19, 19, 21, 21, 21, 21, 21, 21, 22,
        22, 22, 22, 22, 22, 22, 24, 24, 24, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 27,
        27, 27, 27, 27, 27, 28, 28, 28, 28, 28, 30, 30, 30, 30, 32, 32, 32, 33, 33, 35,
    ],
];
const FLAT: Scales = ([[16; 16]; 6], [[16; 64]; 2]);

/// For a whole film, or a long part of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Film {
    pub id: u32,
    /// Both in blocks of 16.
    pub width: usize,
    pub height: usize,
    /// What to leave out at the left, right, top and bottom.
    pub cut: [usize; 4],
    pub number_bits: u32,
    pub order: Order,
    pub most_references: usize,
    pub may_have_gaps: bool,
    pub is_direct_wide: bool,
    scales: Option<Scales>,
    /// Colors go from 0 to 255 instead of from 16 to 235.
    pub is_full: bool,
    /// Which formula they are for, or 2 if nobody knows.
    pub matrix: u32,
}

/// How pictures say when it is their turn.
#[derive(Clone, PartialEq, Eq)]
pub enum Order {
    Written {
        bits: u32,
    },
    Steps {
        is_always_zero: bool,
        for_others: i32,
        steps: Vec<i32>,
    },
    /// They are in the right order already.
    Same,
}

/// Reads weights. Returns nothing if the usual ones are meant.
fn scale_list<const COUNT: usize>(bits: &mut Bits) -> Option<[u8; COUNT]> {
    let mut list = [0; COUNT];
    let (mut last, mut next) = (8, 8);
    for (at, place) in list.iter_mut().enumerate() {
        if next != 0 {
            next = (last + bits.signed()) & 255;
            if at == 0 && next == 0 {
                return None;
            }
        }
        if next != 0 {
            last = next;
        }
        *place = last as u8;
    }
    Some(list)
}

/// Reads all weights. `above` is what counts if the first ones are missing.
fn scales(bits: &mut Bits, above: &Scales, wide: usize) -> Scales {
    let mut scales = *above;
    for at in 0..6 {
        scales.0[at] = if bits.flag() {
            scale_list(bits).unwrap_or(FINE[at / 3])
        } else if at % 3 == 0 {
            above.0[at]
        } else {
            scales.0[at - 1]
        };
    }
    for at in 0..wide {
        if bits.flag() {
            scales.1[at] = scale_list(bits).unwrap_or(FINE_WIDE[at]);
        }
    }
    scales
}

impl Film {
    pub fn read(data: &[u8]) -> Result<Self, &'static str> {
        let mut bits = Bits::new(data);
        let profile = bits.read(8);
        bits.read(16);
        let id = bits.number();
        let mut written = None;
        if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
            if bits.number() != 1 {
                return Err("it has more colors than usual");
            }
            if bits.number() != 0 || bits.number() != 0 {
                return Err("it has more than 8 bits for a color");
            }
            bits.flag();
            if bits.flag() {
                written = Some(scales(&mut bits, &(two(FINE), FINE_WIDE), 2));
            }
        }
        let number_bits = bits.number() + 4;
        let order = match bits.number() {
            0 => Order::Written {
                bits: bits.number() + 4,
            },
            1 => {
                let is_always_zero = bits.flag();
                let (for_others, _) = (bits.signed(), bits.signed());
                let count = bits.number().min(255);
                Order::Steps {
                    is_always_zero,
                    for_others,
                    steps: (0..count).map(|_| bits.signed()).collect(),
                }
            }
            _ => Order::Same,
        };
        let most_references = bits.number().min(16) as usize;
        let may_have_gaps = bits.flag();
        let width = bits.number().saturating_add(1) as usize;
        let height = bits.number().saturating_add(1) as usize;
        if !bits.flag() {
            return Err("it is interlaced");
        }
        let is_direct_wide = bits.flag();
        let mut cut = [0; 4];
        if bits.flag() {
            cut = core::array::from_fn(|_| 2 * bits.number().min(4096) as usize);
        }
        if id > 31 || number_bits > 16 || width * height > 1 << 16 || width.max(height) > 1024 {
            return Err("it is damaged or too large");
        }
        if cut[0] + cut[1] >= width * 16 || cut[2] + cut[3] >= height * 16 {
            return Err("it is damaged");
        }
        let (is_full, matrix) = colors(&mut bits);
        Ok(Self {
            id,
            width,
            height,
            cut,
            number_bits,
            order,
            most_references,
            may_have_gaps,
            is_direct_wide,
            scales: written,
            is_full,
            matrix,
        })
    }
}

/// The weights for a picture on its own are three times the same, and so are the others.
fn two(lists: [[u8; 16]; 2]) -> [[u8; 16]; 6] {
    core::array::from_fn(|at| lists[at / 3])
}

/// Reads what colors mean, if that is there.
fn colors(bits: &mut Bits) -> (bool, u32) {
    let (mut is_full, mut matrix) = (false, 2);
    if bits.flag() {
        if bits.flag() && bits.read(8) == 255 {
            bits.read(32);
        }
        if bits.flag() {
            bits.flag();
        }
        if bits.flag() {
            bits.read(3);
            is_full = bits.flag();
            if bits.flag() {
                bits.read(16);
                matrix = bits.read(8);
            }
        }
    }
    (is_full, matrix)
}

/// For some of the pictures of a film.
#[derive(Clone)]
pub struct Style {
    pub film: u32,
    pub is_arithmetic: bool,
    pub has_order_change: bool,
    /// How many pictures a block can choose from, for both lists.
    pub choices: [usize; 2],
    pub has_weights: bool,
    /// For blocks from two pictures: 0 for none, 1 for written ones, and 2 for those that
    /// come from the time between the pictures.
    pub double_weights: u32,
    pub quant: i32,
    pub color_quants: [i32; 2],
    pub has_smoothing: bool,
    pub is_strict: bool,
    pub has_repeats: bool,
    pub has_wide: bool,
    scales: Option<Scales>,
}

impl Style {
    /// Returns its number, too.
    pub fn read(data: &[u8], films: &[Option<Film>]) -> Result<(usize, Self), &'static str> {
        let mut bits = Bits::new(data);
        let (id, film) = (bits.number() as usize, bits.number());
        let (is_arithmetic, has_order_change) = (bits.flag(), bits.flag());
        if bits.number() != 0 {
            return Err("its parts are in groups");
        }
        let choices = [0; 2].map(|_: usize| bits.number().min(31) as usize + 1);
        let (has_weights, double_weights) = (bits.flag(), bits.read(2));
        let quant = 26 + bits.signed();
        bits.signed();
        let color_quant = bits.signed();
        let mut style = Self {
            film,
            is_arithmetic,
            has_order_change,
            choices,
            has_weights,
            double_weights,
            quant,
            color_quants: [color_quant; 2],
            has_smoothing: bits.flag(),
            is_strict: bits.flag(),
            has_repeats: bits.flag(),
            has_wide: false,
            scales: None,
        };
        if bits.has_more() {
            style.has_wide = bits.flag();
            if bits.flag() {
                let film = films.get(film as usize).and_then(|film| film.as_ref());
                let above = film.and_then(|film| film.scales);
                let above = above.unwrap_or((two(FINE), FINE_WIDE));
                let wide = if style.has_wide { 2 } else { 0 };
                style.scales = Some(scales(&mut bits, &above, wide));
            }
            style.color_quants[1] = bits.signed();
        }
        if id > 255 || film > 31 || bits.is_over() {
            return Err("it is damaged");
        }
        Ok((id, style))
    }

    /// What to multiply the numbers of blocks with.
    pub fn factors(&self, film: &Film) -> Factors {
        const SMALL: [[u32; 3]; 6] = [
            [10, 16, 13],
            [11, 18, 14],
            [13, 20, 16],
            [14, 23, 18],
            [16, 25, 20],
            [18, 29, 23],
        ];
        const WIDE: [[u32; 6]; 6] = [
            [20, 18, 32, 19, 25, 24],
            [22, 19, 35, 21, 28, 26],
            [26, 23, 42, 24, 33, 31],
            [28, 25, 45, 26, 35, 33],
            [32, 28, 51, 30, 40, 38],
            [36, 32, 58, 34, 46, 43],
        ];
        let (small, wide) = self.scales.or(film.scales).unwrap_or(FLAT);
        let mut factors = Factors {
            small: [[[0; 16]; 6]; 6],
            wide: [[[0; 64]; 6]; 2],
        };
        for (list, scales) in small.iter().enumerate() {
            for quant in 0..6 {
                for (&place, &scale) in ZIGZAG.iter().zip(scales) {
                    let (x, y) = (place % 4, place / 4);
                    let kind = match (x % 2, y % 2) {
                        (0, 0) => 0,
                        (1, 1) => 1,
                        _ => 2,
                    };
                    factors.small[list][quant][usize::from(place)] =
                        SMALL[quant][kind] * u32::from(scale);
                }
            }
        }
        for (list, scales) in wide.iter().enumerate() {
            for quant in 0..6 {
                for (&place, &scale) in WIDE_ZIGZAG.iter().zip(scales) {
                    let (x, y) = (place % 8, place / 8);
                    let kind = match (x % 4, y % 4) {
                        (0, 0) => 0,
                        (1 | 3, 1 | 3) => 1,
                        (2, 2) => 2,
                        (0, 1 | 3) | (1 | 3, 0) => 3,
                        (0, 2) | (2, 0) => 4,
                        _ => 5,
                    };
                    factors.wide[list][quant][usize::from(place)] =
                        WIDE[quant][kind] * u32::from(scale);
                }
            }
        }
        factors
    }
}

/// By the kind of block, by the rest of the quantizer after a division by six, and by
/// the place in the block.
pub struct Factors {
    pub small: [[[u32; 16]; 6]; 6],
    pub wide: [[[u32; 64]; 6]; 2],
}
