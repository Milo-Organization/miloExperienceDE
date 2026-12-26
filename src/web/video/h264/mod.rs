//! Decodes H.264, which most videos on the web use. Everything is there but interlaced
//! pictures, more than 8 bits, and colors that are finer than usual.

mod arithmetic;
mod bits;
mod build;
mod codes;
mod contexts;
pub mod frame;
mod header;
mod inter;
mod intra;
mod motion;
mod read;
mod references;
mod sets;
mod simple;
mod slice;
mod smooth;
mod syntax;
mod transform;
mod work;

use alloc::sync::Arc;
use alloc::vec::Vec;
use arithmetic::Arithmetic;
use bits::Bits;
use frame::{Frame, Pool};
use header::{Header, Kind, Mark};
use read::Reader;
use references::References;
use sets::{Factors, Film, Order, Style};
use simple::Simple;
use slice::Slice;
use work::Work;

/// What to do with the pixels before they can be seen.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// How much to leave out at the left, right, top and bottom.
    pub cut: [usize; 4],
    /// Colors go from 0 to 255 instead of from 16 to 235.
    pub is_full: bool,
    /// Which formula they are for, or 2 if nobody knows.
    pub matrix: u32,
}

pub struct Decoder {
    /// How many bytes say how long a part is.
    length_size: usize,
    films: Vec<Option<Film>>,
    styles: Vec<Option<(Style, Factors)>>,
    film: Option<Film>,
    work: Work,
    pool: Pool,
    references: References,
    clock: Clock,
    /// What the slices of the picture say about edges. The first one is not used.
    edges: Vec<smooth::Style>,
}

/// Finds out when it is the turn of a picture.
#[derive(Default)]
struct Clock {
    /// The number of the last picture, and that of the last one for others.
    last: u32,
    last_reference: u32,
    /// What numbers count from after they started over.
    base: i32,
    /// The same for written turns: the high and the low part.
    high: i32,
    low: i32,
}

impl Clock {
    /// Returns the turn, and how far the first half of the lines is after that.
    fn order(&mut self, film: &Film, header: &Header) -> (i32, i32) {
        if header.is_start {
            *self = Self::default();
        } else if header.number < self.last {
            self.base += 1 << film.number_bits;
        }
        self.last = header.number;
        let number = self.base.wrapping_add(header.number as i32);
        match &film.order {
            Order::Written { bits } => {
                let (all, low) = (1 << bits, header.order as i32);
                let high = if low < self.low && self.low - low >= all / 2 {
                    self.high + all
                } else if low > self.low && low - self.low > all / 2 {
                    self.high - all
                } else {
                    self.high
                };
                if header.is_reference {
                    (self.high, self.low) = (high, low);
                }
                let steps = header.order_steps.min(0);
                ((high + low).wrapping_add(steps), steps.wrapping_neg())
            }
            Order::Steps {
                for_others, steps, ..
            } => {
                let mut number = if steps.is_empty() { 0 } else { number };
                if !header.is_reference && number > 0 {
                    number -= 1;
                }
                let mut order = 0i32;
                if number > 0 {
                    let count = steps.len() as i32;
                    let sum = |steps: &[i32]| steps.iter().fold(0i32, |a, &b| a.wrapping_add(b));
                    let (rounds, rest) = ((number - 1) / count, (number - 1) % count);
                    order = rounds.wrapping_mul(sum(steps));
                    order = order.wrapping_add(sum(&steps[..=rest as usize]));
                }
                if !header.is_reference {
                    order = order.wrapping_add(*for_others);
                }
                (order.wrapping_add(header.order_steps), 0)
            }
            Order::Same => (2 * number - i32::from(!header.is_reference), 0),
        }
    }

    /// Everything before was forgotten.
    fn restart(&mut self, low: i32) {
        *self = Self {
            low,
            ..Self::default()
        };
    }
}

/// A picture that is not ready yet.
struct Open {
    header: Header,
    order: i32,
    late: i32,
}

impl Decoder {
    /// `setup` is what the file says before the first picture.
    pub fn new(setup: &[u8]) -> Result<Self, &'static str> {
        let mut decoder = Self {
            length_size: usize::from(setup.get(4).copied().unwrap_or(0) & 3) + 1,
            films: (0..32).map(|_| None).collect(),
            styles: (0..256).map(|_| None).collect(),
            film: None,
            work: Work::new(0, 0),
            pool: Pool::default(),
            references: References::default(),
            clock: Clock::default(),
            edges: Vec::new(),
        };
        let mut rest = setup.get(5..).ok_or("the video has no setup")?;
        // First come the films, and then the styles.
        for mask in [31, 255] {
            let (&count, mut after) = rest.split_first().ok_or("the video has no setup")?;
            for _ in 0..count & mask {
                let (length, data) = after.split_at_checked(2).ok_or("the setup is damaged")?;
                let length = usize::from(length[0]) << 8 | usize::from(length[1]);
                let (part, more) = data
                    .split_at_checked(length)
                    .ok_or("the setup is damaged")?;
                decoder.read_set(part)?;
                after = more;
            }
            rest = after;
        }
        Ok(decoder)
    }

    /// The first film that was described.
    pub fn look(&self) -> Look {
        let film = self.film.as_ref();
        let film = film.or_else(|| self.films.iter().flatten().next());
        film.map_or(Look::default(), |film| Look {
            cut: film.cut,
            is_full: film.is_full,
            matrix: film.matrix,
        })
    }

    /// Forgets everything before, as the next picture is from another place.
    pub fn restart(&mut self) {
        self.references.clear();
        self.clock = Clock::default();
    }

    /// Reads a part that is not a picture.
    fn read_set(&mut self, part: &[u8]) -> Result<(), &'static str> {
        match part.first().map(|kind| kind & 31) {
            Some(7) => {
                let film = Film::read(&bits::unpack(&part[1..]))?;
                let place = film.id as usize;
                self.films[place] = Some(film);
            }
            Some(8) => {
                let (id, style) = Style::read(&bits::unpack(&part[1..]), &self.films)?;
                if let Some(film) = &self.films[style.film as usize] {
                    let factors = style.factors(film);
                    self.styles[id] = Some((style, factors));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Is this a picture that no other one needs?
    pub fn is_for_nobody(&self, mut data: &[u8]) -> bool {
        while let Some((length, rest)) = data.split_at_checked(self.length_size) {
            let length = length
                .iter()
                .fold(0, |sum, &byte| sum << 8 | usize::from(byte));
            let (part, more) = rest.split_at(length.min(rest.len()));
            data = more;
            if let Some(&kind) = part.first().filter(|&kind| matches!(kind & 31, 1 | 5)) {
                return kind & 0x60 == 0;
            }
        }
        false
    }

    /// Decodes one picture. Slices that are damaged are left out, and look like the
    /// picture before.
    pub fn decode(&mut self, mut data: &[u8]) -> Result<Arc<Frame>, &'static str> {
        let mut open = None;
        let mut problem = "there is no picture";
        while let Some((length, rest)) = data.split_at_checked(self.length_size) {
            let length = length
                .iter()
                .fold(0, |sum, &byte| sum << 8 | usize::from(byte));
            let (part, more) = rest.split_at(length.min(rest.len()));
            data = more;
            let Some(&kind) = part.first() else {
                continue;
            };
            let outcome = match kind & 31 {
                1 | 5 => self.slice(&mut open, kind, &bits::unpack(&part[1..])),
                _ => self.read_set(part),
            };
            if let Err(why) = outcome {
                problem = why;
            }
        }
        let open = open.ok_or(problem)?;
        Ok(self.finish(open))
    }

    fn slice(
        &mut self,
        open: &mut Option<Open>,
        kind: u8,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let place = header::style_of(data);
        // It is put back at the end, so that everything else can be changed in between.
        let taken = self.styles.get_mut(place).and_then(Option::take);
        let (style, factors) = taken.ok_or("the style of a slice is missing")?;
        let outcome = self.slice_with(open, kind, data, &style, &factors);
        self.styles[place] = Some((style, factors));
        outcome
    }

    fn slice_with(
        &mut self,
        open: &mut Option<Open>,
        kind: u8,
        data: &[u8],
        style: &Style,
        factors: &Factors,
    ) -> Result<(), &'static str> {
        let film = self.films[style.film as usize].clone();
        let film = film.ok_or("the style of a slice is missing")?;
        let mut bits = Bits::new(data);
        let header = Header::read(&mut bits, kind, &film, style)?;
        if open.is_none() {
            self.start(&film, &header, open);
        }
        let Some(open) = open else {
            return Err("there is no picture");
        };
        let choices = self
            .references
            .choices(&header, open.order, 1 << film.number_bits);
        if header.kind != Kind::Own && choices[0].is_empty()
            || header.kind == Kind::Double && choices[1].is_empty()
        {
            return Err("a picture is missing");
        }
        self.edges.push(smooth::Style {
            smoothing: header.smoothing,
            offsets: header.smooth_offsets,
            color_quants: style.color_quants,
        });
        let number = (self.edges.len() - 1) as u16;
        let slice = Slice::new(&film, style, &header, factors, choices, number, open.order);
        if style.is_arithmetic {
            let syntax = Arithmetic::new(&bits, header.table, header.quant);
            Reader::new(&slice, &mut self.work, syntax).read()
        } else {
            Reader::new(&slice, &mut self.work, Simple::new(bits)).read()
        }
    }

    /// Starts with another picture.
    fn start(&mut self, film: &Film, header: &Header, open: &mut Option<Open>) {
        let (width, height) = (film.width, film.height);
        if self.film.as_ref() != Some(film) {
            if (self.work.width, self.work.height) != (width, height) {
                self.work = Work::new(width, height);
            }
            self.references.clear();
            self.film = Some(film.clone());
        }
        let most = 1 << film.number_bits;
        if header.is_start {
            self.clock.last_reference = 0;
        } else if film.may_have_gaps && header.number != self.clock.last_reference {
            // Some films leave out pictures on purpose, and those count as well.
            let first = (self.clock.last_reference + 1) % most;
            let count = (header.number.wrapping_sub(first) % most) as usize;
            let skipped = count.saturating_sub(film.most_references);
            for step in skipped..count {
                let number = (first + step as u32) % most;
                self.references.number(number, most);
                self.references.fill(number, film.most_references);
            }
        }
        let (order, late) = self.clock.order(film, header);
        self.references.number(header.number, most);
        let mut frame = self.pool.take(width, height);
        frame.order = order;
        self.work.start(frame);
        self.edges.clear();
        self.edges.push(smooth::Style::default());
        *open = Some(Open {
            header: Header {
                changes: [Vec::new(), Vec::new()],
                weights: None,
                marks: header.marks.clone(),
                ..*header
            },
            order,
            late,
        });
    }

    fn finish(&mut self, open: Open) -> Arc<Frame> {
        self.fill_gaps();
        // The first style is only for blocks that are missing.
        self.edges[0].smoothing = 1;
        for y in 0..self.work.height {
            self.work.smooth(y, &self.edges);
        }
        let mut frame = core::mem::replace(&mut self.work.frame, Frame::new(0, 0));
        let header = &open.header;
        let is_new_start = header
            .marks
            .iter()
            .any(|mark| matches!(mark, Mark::ForgetAll));
        if header.is_reference && is_new_start {
            frame.order = 0;
        }
        let frame = Arc::new(frame);
        self.pool.give(&frame);
        if header.is_reference {
            let most = self.film.as_ref().map_or(1, |film| film.most_references);
            self.clock.last_reference = header.number;
            if self.references.keep(frame.clone(), header, most) {
                self.clock.restart(open.late);
            }
        }
        frame
    }

    /// Takes blocks that are missing from the picture before.
    fn fill_gaps(&mut self) {
        let Some(newest) = self.references.newest() else {
            return;
        };
        for (index, info) in self.work.infos.iter().enumerate() {
            if info.slice != 0 {
                continue;
            }
            let (x, y) = (index % self.work.width, index / self.work.width);
            for (at, plane) in self.work.frame.planes.iter_mut().enumerate() {
                let size = if at == 0 { 16 } else { 8 };
                for row in y * size..(y + 1) * size {
                    let start = row * plane.width + x * size;
                    let from = &newest.planes[at].data[start..start + size];
                    plane.data[start..start + size].copy_from_slice(from);
                }
            }
        }
    }
}
