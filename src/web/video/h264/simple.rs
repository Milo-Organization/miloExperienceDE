//! The simpler way to write blocks: short codes for what is common.

use super::bits::Bits;
use super::codes::{COLOR_ZEROS, COUNTS, RUNS, Table, ZEROS};
use super::header::Kind;
use super::syntax::{Group, Request, Syntax};
use super::work::Spot;

/// Which parts have numbers, in the order of how common that is.
const OWN_CODED: [u8; 48] = [
    47, 31, 15, 0, 23, 27, 29, 30, 7, 11, 13, 14, 39, 43, 45, 46, 16, 3, 5, 10, 12, 19, 21, 26, 28,
    35, 37, 42, 44, 1, 2, 4, 8, 17, 18, 20, 24, 6, 9, 22, 25, 32, 33, 34, 36, 40, 38, 41,
];
const OTHER_CODED: [u8; 48] = [
    0, 16, 1, 2, 4, 8, 32, 3, 5, 10, 12, 15, 47, 7, 11, 13, 14, 6, 9, 31, 35, 37, 42, 44, 33, 34,
    36, 40, 39, 43, 45, 46, 17, 18, 20, 24, 19, 21, 26, 28, 23, 27, 29, 30, 22, 25, 38, 41,
];

pub struct Simple<'a> {
    bits: Bits<'a>,
    /// How many more blocks are left out, if that is known.
    skips: Option<u32>,
    is_broken: bool,
}

impl<'a> Simple<'a> {
    pub fn new(bits: Bits<'a>) -> Self {
        Self {
            bits,
            skips: None,
            is_broken: false,
        }
    }

    fn code(&mut self, table: &Table) -> u8 {
        let (meaning, length) = table.find(self.bits.peek());
        self.is_broken |= length == 0;
        self.bits.place += usize::from(length);
        meaning
    }

    /// How many numbers there are, and how many of them are ones at the end.
    fn counts(&mut self, request: &Request) -> (usize, usize) {
        if request.group == Group::ColorAverages {
            let code = usize::from(self.code(&COUNTS[3]));
            return (code / 4, code % 4);
        }
        let around = match request.near.map(|near| near.map(u32::from)) {
            [Some(left), Some(top)] => (left + top).div_ceil(2),
            [near, None] | [None, near] => near.unwrap_or(0),
        };
        let table = match around {
            0..2 => &COUNTS[0],
            2..4 => &COUNTS[1],
            4..8 => &COUNTS[2],
            _ => {
                let code = self.bits.read(6) as usize;
                return if code == 3 {
                    (0, 0)
                } else {
                    (code / 4 + 1, code % 4)
                };
            }
        };
        let code = usize::from(self.code(table));
        (code / 4, code % 4)
    }

    /// One number that is not one of the ones at the end. `size` grows with the numbers.
    fn level(&mut self, size: &mut u32, is_larger: bool) -> i32 {
        let zeros = self.bits.peek().leading_zeros();
        self.bits.place += zeros as usize + 1;
        if zeros > 25 {
            self.is_broken = true;
            return 0;
        }
        let mut code = zeros.min(15) << *size;
        let more = match zeros {
            14 if *size == 0 => 4,
            15.. => zeros - 3,
            _ => *size,
        };
        code += self.bits.read(more);
        if zeros >= 15 && *size == 0 {
            code += 15;
        }
        if zeros >= 16 {
            code += (1 << (zeros - 3)) - 4096;
        }
        if is_larger {
            code += 2;
        }
        *size = (*size).max(1);
        let level = (code / 2 + 1) as i32;
        if level > 3 << (*size - 1) && *size < 6 {
            *size += 1;
        }
        if code.is_multiple_of(2) {
            level
        } else {
            -level
        }
    }
}

impl Syntax for Simple<'_> {
    const IS_ARITHMETIC: bool = false;

    fn is_skipped(&mut self, _: &Spot, _: Kind) -> bool {
        let skips = match self.skips {
            Some(skips) => skips,
            None => self.bits.number(),
        };
        self.skips = skips.checked_sub(1);
        skips > 0
    }

    fn is_end(&mut self) -> bool {
        self.skips.is_none_or(|skips| skips == 0) && !self.bits.has_more()
    }

    fn kind(&mut self, _: &Spot, _: Kind) -> u32 {
        self.bits.number()
    }

    fn part(&mut self, _: Kind) -> u32 {
        self.bits.number()
    }

    fn is_wide(&mut self, _: &Spot) -> bool {
        self.bits.flag()
    }

    fn own_mode(&mut self) -> Option<i8> {
        (!self.bits.flag()).then(|| self.bits.read(3) as i8)
    }

    fn color_mode(&mut self, _: &Spot) -> u8 {
        self.bits.number().min(3) as u8
    }

    fn choice(&mut self, _: [bool; 2], count: usize) -> usize {
        if count == 2 {
            return usize::from(!self.bits.flag());
        }
        self.bits.number() as usize
    }

    fn difference(&mut self, _: [u32; 2]) -> [i32; 2] {
        [self.bits.signed(), self.bits.signed()]
    }

    fn coded(&mut self, _: &Spot, is_own: bool) -> u8 {
        let table = if is_own { &OWN_CODED } else { &OTHER_CODED };
        let coded = table.get(self.bits.number() as usize);
        self.is_broken |= coded.is_none();
        coded.copied().unwrap_or(0)
    }

    fn quant(&mut self) -> i32 {
        self.bits.signed()
    }

    fn no_quant(&mut self) {}

    fn numbers(&mut self, request: &Request, mut put: impl FnMut(usize, i32)) -> u8 {
        let (count, ones) = self.counts(request);
        if count == 0 {
            return 0;
        }
        if count > request.count {
            self.is_broken = true;
            return 0;
        }
        let mut levels = [0; 16];
        let mut size = u32::from(count > 10 && ones < 3);
        for (at, level) in levels[..count].iter_mut().enumerate() {
            *level = if at < ones {
                1 - 2 * self.bits.read(1) as i32
            } else {
                self.level(&mut size, at == ones && ones < 3)
            };
        }
        let mut zeros = if count == request.count {
            0
        } else if request.group == Group::ColorAverages {
            usize::from(self.code(&COLOR_ZEROS[count - 1]))
        } else {
            usize::from(self.code(&ZEROS[count - 1]))
        };
        let mut place = zeros + count;
        if place > request.count {
            self.is_broken = true;
            return 0;
        }
        for (at, &level) in levels[..count].iter().enumerate() {
            place -= 1;
            put(place, level);
            if zeros > 0 && at + 1 < count {
                let run = usize::from(self.code(&RUNS[zeros.min(7) - 1])).min(zeros);
                zeros -= run;
                place -= run;
            }
        }
        count as u8
    }

    fn raw(&mut self, pixels: &mut [u8]) {
        let start = self.bits.place.div_ceil(8);
        let end = start + pixels.len();
        match self.bits.data.get(start..end) {
            Some(data) => pixels.copy_from_slice(data),
            None => self.is_broken = true,
        }
        self.bits.place = end * 8;
    }

    fn is_over(&self) -> bool {
        self.is_broken || self.bits.is_over()
    }
}
