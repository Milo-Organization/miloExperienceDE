//! The other way to write blocks: an arithmetic coder, which guesses each bit from what
//! came before. That needs less room and more time.

use super::bits::Bits;
use super::contexts::{AFTER_RARE, COUNT, RARE, STARTS};
use super::header::Kind;
use super::syntax::{Group, Request, Syntax};
use super::work::{Info, Spot};

pub struct Arithmetic<'a> {
    data: &'a [u8],
    /// The next byte.
    at: usize,
    range: u32,
    /// The number that says what the bits are, with `ahead` more bits after it.
    value: u64,
    ahead: u32,
    /// For each context, the state and the likely bit in the lowest bit.
    states: [u8; COUNT],
    has_quant_change: bool,
    is_broken: bool,
}

/// Where the contexts for the numbers of blocks start, in the order of the groups.
const IS_THERE: [usize; 5] = [85, 89, 93, 97, 101];
const IS_NUMBER: [usize; 6] = [105, 120, 134, 149, 152, 402];
const IS_LAST: [usize; 6] = [166, 181, 195, 210, 213, 417];
const LEVEL: [usize; 6] = [227, 237, 247, 257, 266, 426];

/// Places in large blocks share contexts.
const WIDE_NUMBER: [u8; 63] = [
    0, 1, 2, 3, 4, 5, 5, 4, 4, 3, 3, 4, 4, 4, 5, 5, 4, 4, 4, 4, 3, 3, 6, 7, 7, 7, 8, 9, 10, 9, 8,
    7, 7, 6, 11, 12, 13, 11, 6, 7, 8, 9, 14, 10, 9, 8, 6, 11, 12, 13, 11, 6, 9, 14, 10, 9, 11, 12,
    13, 11, 14, 10, 12,
];
const WIDE_LAST: [u8; 63] = [
    0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    3, 3, 3, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8,
];

/// How many of the blocks at the left and above are like this. The one above counts
/// `above` times.
fn near(spot: &Spot, above: usize, is_it: impl Fn(&Info) -> bool) -> usize {
    usize::from(spot.left.as_ref().is_some_and(&is_it))
        + above * usize::from(spot.top.as_ref().is_some_and(&is_it))
}

impl<'a> Arithmetic<'a> {
    pub fn new(bits: &Bits<'a>, table: usize, quant: i32) -> Self {
        let mut states = [0; COUNT];
        for (state, start) in states.iter_mut().zip(STARTS[table].as_chunks::<2>().0) {
            let (slope, first) = (i32::from(start[0]), i32::from(start[1]));
            let likely = (((slope * quant) >> 4) + first).clamp(1, 126);
            *state = if likely <= 63 {
                (63 - likely) * 2
            } else {
                (likely - 64) * 2 + 1
            } as u8;
        }
        let mut coder = Self {
            data: bits.data,
            at: bits.place.div_ceil(8),
            range: 0,
            value: 0,
            ahead: 0,
            states,
            has_quant_change: false,
            is_broken: false,
        };
        coder.start();
        coder
    }

    fn start(&mut self) {
        self.range = 510;
        (self.value, self.ahead) = (0, 0);
        self.fill();
        self.ahead -= 9;
    }

    /// Reads 32 more bits.
    fn fill(&mut self) {
        let word = match self.data.get(self.at..self.at + 4) {
            Some(bytes) => u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            None => (self.at..self.at + 4).fold(0, |word, at| {
                word << 8 | u32::from(self.data.get(at).copied().unwrap_or(0))
            }),
        };
        self.at += 4;
        self.value = self.value << 32 | u64::from(word);
        self.ahead += 32;
    }

    fn bit(&mut self, context: usize) -> bool {
        if self.ahead < 8 {
            self.fill();
        }
        let state = self.states[context];
        let rare = u32::from(RARE[usize::from(state >> 1)][(self.range >> 6 & 3) as usize]);
        self.range -= rare;
        let line = u64::from(self.range) << self.ahead;
        if self.value < line {
            // The likely one.
            if state < 124 {
                self.states[context] = state + 2;
            }
            let shift = u32::from(self.range < 256);
            self.range <<= shift;
            self.ahead -= shift;
            state & 1 != 0
        } else {
            self.value -= line;
            let shift = rare.leading_zeros() - 23;
            self.range = rare << shift;
            self.ahead -= shift;
            let likely = if state < 2 { state ^ 1 } else { state } & 1;
            self.states[context] = (AFTER_RARE[usize::from(state >> 1)] * 2) | likely;
            state & 1 == 0
        }
    }

    /// A bit that is as likely to be zero as one.
    fn even(&mut self) -> bool {
        if self.ahead < 8 {
            self.fill();
        }
        self.ahead -= 1;
        let line = u64::from(self.range) << self.ahead;
        let is_one = self.value >= line;
        if is_one {
            self.value -= line;
        }
        is_one
    }

    /// Is this the end?
    fn end(&mut self) -> bool {
        if self.ahead < 8 {
            self.fill();
        }
        self.range -= 2;
        if self.value >= u64::from(self.range) << self.ahead {
            return true;
        }
        let shift = u32::from(self.range < 256);
        self.range <<= shift;
        self.ahead -= shift;
        false
    }

    /// A number without contexts, that starts with `size` bits.
    fn long(&mut self, mut size: u32) -> u32 {
        let mut number = 0;
        while self.even() {
            number += 1 << size;
            size += 1;
            if size > 24 {
                self.is_broken = true;
                return 0;
            }
        }
        for at in (0..size).rev() {
            number += u32::from(self.even()) << at;
        }
        number
    }

    /// A block that stands for itself. In other slices, there are fewer contexts.
    fn own_kind(&mut self, first: usize, is_own_slice: bool) -> u32 {
        if !self.bit(first) {
            return 0;
        }
        if self.end() {
            return 25;
        }
        let more = usize::from(is_own_slice);
        // The first one had three contexts then, but only the last of them is in the way.
        let rest = if is_own_slice { 5 } else { first };
        let mut kind = 1 + 12 * u32::from(self.bit(rest + 1));
        if self.bit(rest + 2) {
            kind += 4 + 4 * u32::from(self.bit(rest + 2 + more));
        }
        kind += 2 * u32::from(self.bit(rest + 3 + more));
        kind + u32::from(self.bit(rest + 3 + 2 * more))
    }

    fn movement(&mut self, first: usize, near: u32) -> i32 {
        let start = match near {
            0..3 => 0,
            3..33 => 1,
            _ => 2,
        };
        if !self.bit(first + start) {
            return 0;
        }
        let mut size = 1;
        while size < 9 && self.bit(first + 2 + (size as usize).min(4)) {
            size += 1;
        }
        if size == 9 {
            size += self.long(3);
        }
        if self.even() {
            -(size as i32)
        } else {
            size as i32
        }
    }
}

impl Syntax for Arithmetic<'_> {
    const IS_ARITHMETIC: bool = true;

    fn is_skipped(&mut self, spot: &Spot, kind: Kind) -> bool {
        let first = if kind == Kind::Double { 24 } else { 11 };
        self.bit(first + near(spot, 1, |info| !info.is_skipped))
    }

    fn is_end(&mut self) -> bool {
        self.end()
    }

    fn kind(&mut self, spot: &Spot, kind: Kind) -> u32 {
        match kind {
            Kind::Own => self.own_kind(3 + near(spot, 1, |info| info.is_large), true),
            Kind::Single => {
                if self.bit(14) {
                    5 + self.own_kind(17, false)
                } else if self.bit(15) {
                    2 - u32::from(self.bit(17))
                } else {
                    3 * u32::from(self.bit(16))
                }
            }
            Kind::Double => {
                if !self.bit(27 + near(spot, 1, |info| !info.is_direct)) {
                    return 0;
                }
                if !self.bit(30) {
                    return 1 + u32::from(self.bit(32));
                }
                let mut bits = u32::from(self.bit(31));
                for _ in 0..3 {
                    bits = bits * 2 + u32::from(self.bit(32));
                }
                match bits {
                    0..8 => bits + 3,
                    13 => 23 + self.own_kind(32, false),
                    14 => 11,
                    15 => 22,
                    _ => bits * 2 + u32::from(self.bit(32)) - 4,
                }
            }
        }
    }

    fn part(&mut self, kind: Kind) -> u32 {
        if kind == Kind::Single {
            return if self.bit(21) {
                0
            } else if !self.bit(22) {
                1
            } else if self.bit(23) {
                2
            } else {
                3
            };
        }
        if !self.bit(36) {
            return 0;
        }
        if !self.bit(37) {
            return 1 + u32::from(self.bit(39));
        }
        let mut part = 3;
        if self.bit(38) {
            if self.bit(39) {
                return 11 + u32::from(self.bit(39));
            }
            part += 4;
        }
        part += 2 * u32::from(self.bit(39));
        part + u32::from(self.bit(39))
    }

    fn is_wide(&mut self, spot: &Spot) -> bool {
        self.bit(399 + near(spot, 1, |info| info.is_wide))
    }

    fn own_mode(&mut self) -> Option<i8> {
        if self.bit(68) {
            return None;
        }
        let bits = [0, 1, 2].map(|at| i8::from(self.bit(69)) << at);
        Some(bits.iter().sum())
    }

    fn color_mode(&mut self, spot: &Spot) -> u8 {
        if !self.bit(64 + near(spot, 1, |info| info.color_mode != 0)) {
            0
        } else if !self.bit(67) {
            1
        } else {
            2 + u8::from(self.bit(67))
        }
    }

    fn choice(&mut self, near: [bool; 2], _: usize) -> usize {
        let mut context = usize::from(near[0]) + 2 * usize::from(near[1]);
        let mut choice = 0;
        while self.bit(54 + context) {
            choice += 1;
            context = context / 4 + 4;
            if choice > 32 {
                self.is_broken = true;
                break;
            }
        }
        choice
    }

    fn difference(&mut self, near: [u32; 2]) -> [i32; 2] {
        [self.movement(40, near[0]), self.movement(47, near[1])]
    }

    fn coded(&mut self, spot: &Spot, _: bool) -> u8 {
        let mut coded = 0;
        // Which quarter is at the left and above, and whether that is in another block.
        const NEAR: [[(u8, bool); 2]; 4] = [
            [(1, true), (2, true)],
            [(0, false), (3, true)],
            [(3, true), (0, false)],
            [(2, false), (1, false)],
        ];
        for (quarter, near) in NEAR.iter().enumerate() {
            let is_empty = |(at, is_other): (u8, bool), other: Option<Info>| {
                let near = if is_other {
                    other.map_or(15, |info| info.coded)
                } else {
                    coded
                };
                usize::from(near >> at & 1 == 0)
            };
            let context = is_empty(near[0], spot.left) + 2 * is_empty(near[1], spot.top);
            coded |= u8::from(self.bit(73 + context)) << quarter;
        }
        if self.bit(77 + near(spot, 2, |info| info.coded >> 4 != 0)) {
            let is_all = self.bit(81 + near(spot, 2, |info| info.coded >> 4 == 2));
            coded |= if is_all { 32 } else { 16 };
        }
        coded
    }

    fn quant(&mut self) -> i32 {
        let mut context = usize::from(self.has_quant_change);
        let mut number = 0;
        while self.bit(60 + context) {
            context = context / 2 + 2;
            number += 1;
            if number > 104 {
                self.is_broken = true;
                break;
            }
        }
        self.has_quant_change = number != 0;
        let half = (number + 1) / 2;
        if number % 2 == 1 { half } else { -half }
    }

    fn no_quant(&mut self) {
        self.has_quant_change = false;
    }

    fn numbers(&mut self, request: &Request, mut put: impl FnMut(usize, i32)) -> u8 {
        let group = request.group as usize;
        if request.group != Group::Wide {
            let [left, top] = request
                .near
                .map(|near| usize::from(near.map_or(request.is_own, |count| count != 0)));
            if !self.bit(IS_THERE[group] + left + 2 * top) {
                return 0;
            }
        }
        // First comes where the numbers are.
        let mut places = [0; 64];
        let mut count = 0;
        let (is_number, is_last) = (IS_NUMBER[group], IS_LAST[group]);
        let mut place = 0;
        loop {
            if place == request.count - 1 {
                places[count] = place as u8;
                count += 1;
                break;
            }
            let (number, last) = match request.group {
                Group::Wide => (WIDE_NUMBER[place].into(), WIDE_LAST[place].into()),
                _ => (place, place),
            };
            if self.bit(is_number + number) {
                places[count] = place as u8;
                count += 1;
                if self.bit(is_last + last) {
                    break;
                }
            }
            place += 1;
        }
        // Then the numbers follow, and the last one is first.
        let first = LEVEL[group];
        let most_large = if request.group == Group::ColorAverages {
            3
        } else {
            4
        };
        let (mut ones, mut large) = (0, 0);
        for &place in places[..count].iter().rev() {
            let context = if large > 0 { 0 } else { (ones + 1).min(4) };
            let mut level = 1;
            if self.bit(first + context) {
                level = 2;
                let context = first + 5 + large.min(most_large);
                while level < 15 && self.bit(context) {
                    level += 1;
                }
                if level == 15 {
                    level += self.long(0) as i32;
                }
                large += 1;
            } else {
                ones += 1;
            }
            put(place.into(), if self.even() { -level } else { level });
        }
        count as u8
    }

    fn raw(&mut self, pixels: &mut [u8]) {
        // What it has read ahead is not used.
        let start = self.at - self.ahead as usize / 8;
        let end = start + pixels.len();
        match self.data.get(start..end) {
            Some(data) => pixels.copy_from_slice(data),
            None => self.is_broken = true,
        }
        self.at = end;
        self.start();
        self.no_quant();
    }

    fn is_over(&self) -> bool {
        // It reads a few bytes ahead.
        self.is_broken || self.at > self.data.len() + 16
    }
}
