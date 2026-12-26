//! Reads the blocks of a slice.

use super::frame::NONE;
use super::header::Kind;
use super::motion::Part;
use super::slice::Slice;
use super::syntax::{Group, Request, Syntax};
use super::transform::{self, WIDE_ZIGZAG, ZIGZAG};
use super::work::{Info, PLACES, Spot, TURNS, Work};

/// The numbers of a large block, which are ready to be turned into pixels.
pub struct Numbers {
    /// 16 blocks in the order in which they are written, or four with 64 numbers each.
    pub light: [i32; 256],
    pub colors: [[i32; 64]; 2],
}

/// How a block that stands for itself is guessed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Own {
    Small,
    Large(u8),
}

pub struct Reader<'a, S> {
    pub slice: &'a Slice<'a>,
    pub work: &'a mut Work,
    syntax: S,
    pub numbers: Numbers,
    quant: i32,
}

/// The quantizer for the colors, from 30 on. Below that, it is the same as that for light.
const COLOR_QUANTS: [u8; 22] = [
    29, 30, 31, 32, 32, 33, 34, 34, 35, 35, 36, 36, 37, 37, 37, 38, 38, 38, 39, 39, 39, 39,
];

pub fn color_quant(quant: i32, more: i32) -> i32 {
    let quant = (quant + more).clamp(0, 51);
    COLOR_QUANTS
        .get((quant - 30) as usize)
        .map_or(quant, |&quant| i32::from(quant))
}

/// Multiplies a number, and shifts it by a sixth of the quantizer. `down` is how far it
/// goes back for that.
fn scale(level: i32, factor: u32, quant: i32, down: i32) -> i32 {
    let value = level.wrapping_mul(factor as i32);
    let shift = quant / 6 - down;
    if shift >= 0 {
        value << shift
    } else {
        value.wrapping_add(1 << (-shift - 1)) >> -shift
    }
}

type Outcome = Result<(), &'static str>;

impl<'a, S: Syntax> Reader<'a, S> {
    pub fn new(slice: &'a Slice<'a>, work: &'a mut Work, syntax: S) -> Self {
        Self {
            slice,
            quant: slice.header.quant,
            work,
            syntax,
            numbers: Numbers {
                light: [0; 256],
                colors: [[0; 64]; 2],
            },
        }
    }

    pub fn read(&mut self) -> Outcome {
        let kind = self.slice.header.kind;
        for index in self.slice.header.first..self.work.infos.len() {
            let spot = self.work.spot(index, self.slice.number);
            let mut info = Info {
                slice: self.slice.number,
                quant: self.quant as i8,
                ..Info::default()
            };
            if kind != Kind::Own && self.syntax.is_skipped(&spot, kind) {
                info.is_skipped = true;
                info.is_direct = kind == Kind::Double;
                self.syntax.no_quant();
                if info.is_direct {
                    self.work.direct(self.slice, &spot, [true; 4]);
                } else {
                    self.work.skip(self.slice, &spot);
                }
                self.leave_modes(&spot);
                self.work.copy(self.slice, &spot);
            } else {
                self.block(&spot, &mut info)?;
            }
            self.work.infos[index] = info;
            if self.syntax.is_over() {
                return Err("a slice is damaged");
            }
            if self.syntax.is_end() {
                return Ok(());
            }
        }
        Err("a slice is too long")
    }

    fn block(&mut self, spot: &Spot, info: &mut Info) -> Outcome {
        let kind = self.slice.header.kind;
        let number = self.syntax.kind(spot, kind);
        let first_own = match kind {
            Kind::Own => 0,
            Kind::Single => 5,
            Kind::Double => 23,
        };
        let has_wide = self.slice.style.has_wide;
        let Some(own) = number.checked_sub(first_own) else {
            let is_fine_wide = self.movement(spot, info, number)?;
            info.coded = self.syntax.coded(spot, false);
            if info.coded & 15 != 0 && has_wide && is_fine_wide {
                info.is_wide = self.syntax.is_wide(spot);
            }
            self.leave_modes(spot);
            self.work.copy(self.slice, spot);
            self.read_numbers(spot, info)?;
            self.work.add_light(spot, info, &mut self.numbers);
            self.work.add_colors(spot, &mut self.numbers);
            return Ok(());
        };
        info.is_own = true;
        let own = match own {
            0 => {
                info.is_wide = has_wide && self.syntax.is_wide(spot);
                self.own_modes(spot, info.is_wide);
                Own::Small
            }
            1..25 => {
                info.is_large = true;
                info.coded = (((own - 1) / 4 % 3) << 4) as u8 | if own > 12 { 15 } else { 0 };
                Own::Large(((own - 1) % 4) as u8)
            }
            25 => {
                self.raw(spot, info);
                return Ok(());
            }
            _ => return Err("there is an unknown kind of block"),
        };
        info.color_mode = self.syntax.color_mode(spot);
        if own == Own::Small {
            info.coded = self.syntax.coded(spot, true);
        }
        self.read_numbers(spot, info)?;
        let is_strict = self.slice.style.is_strict;
        self.work
            .build(spot, info, own, is_strict, &mut self.numbers)
    }

    /// Pixels as they are.
    fn raw(&mut self, spot: &Spot, info: &mut Info) {
        let mut pixels = [0; 384];
        self.syntax.raw(&mut pixels);
        let (light, colors) = pixels.split_at(256);
        for (at, plane) in self.work.frame.planes.iter_mut().enumerate() {
            let (size, data) = match at {
                0 => (16, light),
                _ => (8, &colors[(at - 1) * 64..][..64]),
            };
            let start = (spot.y * plane.width + spot.x) * size;
            let rows = plane.data[start..].chunks_mut(plane.width);
            for (row, from) in rows.zip(data.chunks(size)) {
                row[..size].copy_from_slice(from);
            }
            let blocks = size / 4;
            let start = (spot.y * blocks * self.work.width + spot.x) * blocks;
            for y in 0..blocks {
                let row = start + y * blocks * self.work.width;
                self.work.counts[at][row..row + blocks].fill(16);
            }
        }
        info.is_large = true;
        (info.coded, info.averages, info.filled) = (47, 7, u16::MAX);
        // This counts for the edges, but not for the next block.
        info.quant = 0;
    }

    /// Other blocks stand in the way of guesses if they come from other pictures and the
    /// style is strict about that.
    fn leave_modes(&mut self, spot: &Spot) {
        if self.slice.style.is_strict {
            self.set_modes(spot, 0, 0, 4, NONE);
        }
    }

    fn set_modes(&mut self, spot: &Spot, x: usize, y: usize, size: usize, mode: i8) {
        let stride = 4 * self.work.width;
        let start = (spot.y * 4 + y) * stride + spot.x * 4 + x;
        for row in 0..size {
            self.work.modes[start + row * stride..][..size].fill(mode);
        }
    }

    /// How the small blocks are guessed. That is itself guessed from those around.
    fn own_modes(&mut self, spot: &Spot, is_wide: bool) {
        let size = if is_wide { 2 } else { 1 };
        let stride = 4 * self.work.width;
        for &(x, y) in PLACES.iter().step_by(size * size) {
            let at = (spot.y * 4 + y) * stride + spot.x * 4 + x;
            let left = x > 0 || spot.left.is_some();
            let top = y > 0 || spot.top.is_some();
            let left = if left { self.work.modes[at - 1] } else { NONE };
            let top = if top {
                self.work.modes[at - stride]
            } else {
                NONE
            };
            let expected = left.min(top);
            let expected = if expected < 0 { 2 } else { expected };
            let mode = match self.syntax.own_mode() {
                Some(mode) if mode >= expected => mode + 1,
                Some(mode) => mode,
                None => expected,
            };
            self.set_modes(spot, x, y, size, mode);
        }
    }

    /// Reads where a block comes from. Returns whether it may have small blocks of 8 by 8
    /// pixels.
    fn movement(
        &mut self,
        spot: &Spot,
        info: &mut Info,
        number: u32,
    ) -> Result<bool, &'static str> {
        let is_double = self.slice.header.kind == Kind::Double;
        let part = |x, y, width, height| Part {
            x,
            y,
            width,
            height,
        };
        let (count, width, height) = match (is_double, number) {
            (true, 0) => {
                info.is_direct = true;
                self.work.direct(self.slice, spot, [true; 4]);
                return Ok(self.slice.film.is_direct_wide);
            }
            (false, 3 | 4) | (true, 22) => return self.quarters(spot, number == 4),
            (false, 0) | (true, 1..4) => (1, 4, 4),
            (false, 1) => (2, 4, 2),
            (true, _) if number.is_multiple_of(2) => (2, 4, 2),
            _ => (2, 2, 4),
        };
        // Which lists each part has. One bit is for each.
        const LISTS: [[u8; 2]; 9] = [
            [1, 1],
            [2, 2],
            [1, 2],
            [2, 1],
            [1, 3],
            [2, 3],
            [3, 1],
            [3, 2],
            [3, 3],
        ];
        let lists = match (is_double, number) {
            (false, _) => [1, 1],
            (true, 1..4) => [number as u8; 2],
            _ => LISTS[(number as usize - 4) / 2],
        };
        let parts = [
            part(0, 0, width, height),
            part(4 - width, 4 - height, width, height),
        ];
        let mut choices = [[NONE; 2]; 2];
        for (list, choices) in choices.iter_mut().enumerate() {
            for at in 0..count {
                if lists[at] >> list & 1 != 0 {
                    choices[at] = self.choice(spot, list, parts[at])?;
                }
            }
        }
        for (list, choices) in choices.iter().enumerate() {
            for at in 0..count {
                if choices[at] >= 0 {
                    self.read_move(spot, list, parts[at], choices[at]);
                }
            }
        }
        Ok(true)
    }

    /// Reads which picture a part comes from.
    fn choice(&mut self, spot: &Spot, list: usize, part: Part) -> Result<i8, &'static str> {
        let choices = &self.slice.choices[list];
        let stride = 2 * self.work.width;
        let (x, y) = (part.x / 2, part.y / 2);
        let start = (spot.y * 2 + y) * stride + spot.x * 2 + x;
        let mut choice = 0;
        if choices.len() > 1 {
            let chosen = &self.work.chosen[list];
            let near = [
                (x > 0 || spot.left.is_some()) && chosen[start - 1],
                (y > 0 || spot.top.is_some()) && chosen[start - stride],
            ];
            choice = self.syntax.choice(near, choices.len());
        }
        let source = choices.get(choice).ok_or("a picture is missing")?;
        let source = source.frame.id;
        for y in (0..part.height).step_by(2) {
            for x in (0..part.width).step_by(2) {
                let quarter = (part.y + y) + (part.x + x) / 2;
                self.work.choose(list, spot, quarter, choice as i8, source);
                self.work.chosen[list][start + y / 2 * stride + x / 2] = choice > 0;
            }
        }
        Ok(choice as i8)
    }

    /// Reads the movement of a part.
    fn read_move(&mut self, spot: &Spot, list: usize, part: Part, choice: i8) {
        let guess = self.work.guess(spot, list, part, choice);
        let stride = 4 * self.work.width;
        let start = (spot.y * 4 + part.y) * stride + spot.x * 4 + part.x;
        let mut near = [0; 2];
        if S::IS_ARITHMETIC {
            let differences = &self.work.differences[list];
            let mut add = |at: usize| {
                for (sum, step) in near.iter_mut().zip(differences[at]) {
                    *sum += u32::from(step);
                }
            };
            if part.x > 0 || spot.left.is_some() {
                add(start - 1);
            }
            if part.y > 0 || spot.top.is_some() {
                add(start - stride);
            }
        }
        let steps = self.syntax.difference(near);
        let value = [0, 1].map(|at: usize| guess[at].wrapping_add(steps[at] as i16));
        self.work.set_move(list, spot, part, value);
        if S::IS_ARITHMETIC {
            let steps = steps.map(|step| step.unsigned_abs().min(127) as u8);
            for row in 0..part.height {
                self.work.differences[list][start + row * stride..][..part.width].fill(steps);
            }
        }
    }

    /// The same for a block whose quarters are apart.
    fn quarters(&mut self, spot: &Spot, is_first_picture: bool) -> Result<bool, &'static str> {
        let kind = self.slice.header.kind;
        let mut is_fine_wide = true;
        let (mut lists, mut shapes, mut direct) = ([0; 4], [0; 4], [false; 4]);
        for quarter in 0..4 {
            let number = self.syntax.part(kind);
            (lists[quarter], shapes[quarter]) = match (kind, number) {
                (Kind::Double, 0) => {
                    direct[quarter] = true;
                    is_fine_wide &= self.slice.film.is_direct_wide;
                    continue;
                }
                (Kind::Double, 1..4) => (number as u8, 0),
                (Kind::Double, 4..10) => (number as u8 / 2 - 1, number % 2 + 1),
                (Kind::Double, 10..13) => (number as u8 - 9, 3),
                (Kind::Single, 0..4) => (1, number),
                _ => return Err("there is an unknown kind of block"),
            };
            is_fine_wide &= shapes[quarter] == 0;
        }
        if direct.contains(&true) {
            self.work.direct(self.slice, spot, direct);
        }
        let start = |quarter: usize| (quarter % 2 * 2, quarter / 2 * 2);
        let mut choices = [[NONE; 4]; 2];
        for (list, choices) in choices.iter_mut().enumerate() {
            for quarter in 0..4 {
                if lists[quarter] >> list & 1 == 0 {
                    continue;
                }
                let (x, y) = start(quarter);
                let part = Part {
                    x,
                    y,
                    width: 2,
                    height: 2,
                };
                choices[quarter] = if is_first_picture {
                    let source = self.slice.choices[0][0].frame.id;
                    self.work.choose(0, spot, quarter, 0, source);
                    0
                } else {
                    self.choice(spot, list, part)?
                };
            }
        }
        for (list, choices) in choices.iter().enumerate() {
            for quarter in 0..4 {
                if choices[quarter] < 0 {
                    continue;
                }
                let (left, top) = start(quarter);
                let (width, height) = [(2, 2), (2, 1), (1, 2), (1, 1)][shapes[quarter] as usize];
                for y in (0..2).step_by(height) {
                    for x in (0..2).step_by(width) {
                        let part = Part {
                            x: left + x,
                            y: top + y,
                            width,
                            height,
                        };
                        self.read_move(spot, list, part, choices[quarter]);
                    }
                }
            }
        }
        Ok(is_fine_wide)
    }

    /// Reads the numbers of all small blocks.
    fn read_numbers(&mut self, spot: &Spot, info: &mut Info) -> Outcome {
        if info.coded == 0 && !info.is_large {
            self.syntax.no_quant();
            return Ok(());
        }
        let change = self.syntax.quant();
        if !(-26..=25).contains(&change) {
            return Err("a slice is damaged");
        }
        self.quant = (self.quant + change).rem_euclid(52);
        info.quant = self.quant as i8;
        if info.is_large {
            self.read_averages(spot, info);
        }
        for quarter in 0..4 {
            if info.coded >> quarter & 1 == 0 {
                continue;
            }
            if info.is_wide {
                self.read_wide(spot, info, quarter);
            } else {
                for block in quarter * 4..quarter * 4 + 4 {
                    self.read_small(spot, info, block);
                }
            }
        }
        if info.coded >> 4 != 0 {
            self.read_colors(spot, info);
        }
        Ok(())
    }

    /// How many numbers the blocks at the left and above have. `x` and `y` are in the
    /// large block, and `size` is how many it has.
    fn counts(
        &self,
        spot: &Spot,
        plane: usize,
        (x, y): (usize, usize),
        size: usize,
    ) -> ([Option<u8>; 2], usize) {
        let stride = size * self.work.width;
        let at = (spot.y * size + y) * stride + spot.x * size + x;
        let counts = &self.work.counts[plane];
        let near = [
            (x > 0 || spot.left.is_some()).then(|| counts[at - 1]),
            (y > 0 || spot.top.is_some()).then(|| counts[at - stride]),
        ];
        (near, at)
    }

    /// Whether the averages of the blocks at the left and above have numbers.
    fn averages(spot: &Spot, plane: usize) -> [Option<u8>; 2] {
        [spot.left, spot.top].map(|info| info.map(|info| info.averages >> plane & 1))
    }

    fn read_averages(&mut self, spot: &Spot, info: &mut Info) {
        let near = if S::IS_ARITHMETIC {
            Self::averages(spot, 0)
        } else {
            self.counts(spot, 0, (0, 0), 4).0
        };
        let request = Request {
            group: Group::Averages,
            count: 16,
            near,
            is_own: true,
        };
        let mut block = [0; 16];
        let put = |place: usize, level| block[usize::from(ZIGZAG[place & 15])] = level;
        let count = self.syntax.numbers(&request, put);
        if count == 0 {
            return;
        }
        info.averages |= 1;
        let factor = self.slice.factors.small[0][self.quant as usize % 6][0];
        transform::averages(&mut block, factor, self.quant);
        for (value, turn) in block.iter().zip(TURNS.as_flattened()) {
            self.numbers.light[usize::from(*turn) * 16] = *value;
        }
    }

    fn read_small(&mut self, spot: &Spot, info: &mut Info, block: usize) {
        let (x, y) = PLACES[block];
        let (near, at) = self.counts(spot, 0, (x, y), 4);
        let first = usize::from(info.is_large);
        let request = Request {
            group: if info.is_large {
                Group::Details
            } else {
                Group::Small
            },
            count: 16 - first,
            near,
            is_own: info.is_own,
        };
        let quant = self.quant;
        let list = if info.is_own { 0 } else { 3 };
        let factors = &self.slice.factors.small[list][quant as usize % 6];
        let numbers = &mut self.numbers.light[block * 16..][..16];
        let count = self.syntax.numbers(&request, |place, level| {
            let place = usize::from(ZIGZAG[(place + first) & 15]);
            numbers[place] = scale(level, factors[place], quant, 4);
        });
        self.work.counts[0][at] = count;
        info.filled |= u16::from(count > 0) << (y * 4 + x);
    }

    fn read_wide(&mut self, spot: &Spot, info: &mut Info, quarter: usize) {
        let quant = self.quant;
        let list = usize::from(!info.is_own);
        let factors = &self.slice.factors.wide[list][quant as usize % 6];
        let stride = 4 * self.work.width;
        // The simple way has four lists that take turns.
        let lists = if S::IS_ARITHMETIC { 1 } else { 4 };
        let mut all = 0;
        for turn in 0..lists {
            let (x, y) = PLACES[quarter * 4 + turn];
            let (near, at) = self.counts(spot, 0, (x, y), 4);
            let request = Request {
                group: if lists == 1 {
                    Group::Wide
                } else {
                    Group::Small
                },
                count: 64 / lists,
                near,
                is_own: info.is_own,
            };
            let numbers = &mut self.numbers.light[quarter * 64..][..64];
            let count = self.syntax.numbers(&request, |place, level| {
                let place = usize::from(WIDE_ZIGZAG[(place * lists + turn) & 63]);
                numbers[place] = scale(level, factors[place], quant, 6);
            });
            all |= count;
            let counts = &mut self.work.counts[0];
            counts[at] = count;
            if lists == 1 {
                for at in [at + 1, at + stride, at + stride + 1] {
                    counts[at] = count;
                }
            }
        }
        if all > 0 {
            let (x, y) = PLACES[quarter * 4];
            info.filled |= 0x33 << (y * 4 + x);
        }
    }

    fn read_colors(&mut self, spot: &Spot, info: &mut Info) {
        let quants = self.slice.style.color_quants;
        let quants = quants.map(|more| color_quant(self.quant, more));
        let list = if info.is_own { 1 } else { 4 };
        let factors =
            [0, 1].map(|at| &self.slice.factors.small[list + at][quants[at] as usize % 6]);
        for color in 0..2 {
            let request = Request {
                group: Group::ColorAverages,
                count: 4,
                near: Self::averages(spot, color + 1),
                is_own: info.is_own,
            };
            let mut block = [0; 4];
            let put = |place: usize, level| block[place & 3] = level;
            if self.syntax.numbers(&request, put) == 0 {
                continue;
            }
            info.averages |= 2 << color;
            let averages = transform::color_averages(block, factors[color][0], quants[color]);
            for (at, value) in averages.into_iter().enumerate() {
                self.numbers.colors[color][at * 16] = value;
            }
        }
        if info.coded >> 4 != 2 {
            return;
        }
        for color in 0..2 {
            for block in 0..4 {
                let (near, at) = self.counts(spot, color + 1, (block % 2, block / 2), 2);
                let request = Request {
                    group: Group::ColorDetails,
                    count: 15,
                    near,
                    is_own: info.is_own,
                };
                let numbers = &mut self.numbers.colors[color][block * 16..][..16];
                let count = self.syntax.numbers(&request, |place, level| {
                    let place = usize::from(ZIGZAG[(place + 1) & 15]);
                    numbers[place] = scale(level, factors[color][place], quants[color], 4);
                });
                self.work.counts[color + 1][at] = count;
            }
        }
    }
}
