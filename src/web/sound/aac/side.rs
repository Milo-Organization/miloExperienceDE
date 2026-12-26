//! What a frame says about its lines before they come.

use super::lines::LINES;
use super::setup::Setup;
use super::tables;
use crate::sound::bits::Bits;
use alloc::vec::Vec;

/// How the samples of a frame overlap with those before and after.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Long,
    /// The next one is short.
    Start,
    /// Eight short ones, for sounds that start at once.
    Short,
    /// The last one was short.
    Stop,
}

#[derive(Clone)]
pub struct Frame {
    pub kind: Kind,
    /// Which of two windows it has.
    pub is_narrow: bool,
    /// How many bands have something.
    pub count: usize,
    /// How many short ones have the same factors, for each group.
    pub groups: Vec<usize>,
    /// Where bands start.
    pub bands: &'static [u16],
}

impl Frame {
    pub fn read(bits: &mut Bits, setup: &Setup) -> Result<Self, &'static str> {
        bits.take(1);
        let kind = [Kind::Long, Kind::Start, Kind::Short, Kind::Stop][bits.take(2)];
        let is_narrow = bits.is_set();
        let mut groups = Vec::from([1]);
        let count = if kind == Kind::Short {
            let count = bits.take(4);
            for _ in 0..7 {
                match groups.last_mut() {
                    Some(last) if bits.is_set() => *last += 1,
                    _ => groups.push(1),
                }
            }
            count
        } else {
            let count = bits.take(6);
            if bits.is_set() {
                return Err("it is an uncommon kind of AAC");
            }
            count
        };
        let bands = tables::bands(setup.kind, kind == Kind::Short);
        if count >= bands.len() {
            return Err("a frame has too many bands");
        }
        Ok(Self {
            kind,
            is_narrow,
            count,
            groups,
            bands,
        })
    }

    /// The lines of each band of each group, for all short ones in it. Gives the number of
    /// the band, and where the lines start and end.
    pub fn parts(&self) -> impl Iterator<Item = (usize, usize, usize)> {
        let mut first = 0;
        self.groups
            .iter()
            .enumerate()
            .flat_map(move |(group, &size)| {
                let start = first;
                first += size;
                (0..self.count).flat_map(move |band| {
                    (start..start + size).map(move |short| {
                        let place = |band: usize| short * LINES / 8 + usize::from(self.bands[band]);
                        (group * self.count + band, place(band), place(band + 1))
                    })
                })
            })
    }
}

/// What the lines of a band are.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Use {
    #[default]
    Nothing,
    /// They are written with this book.
    Book(u8),
    /// Nobody can tell this from noise.
    Noise,
    /// The same as the left side, but not as loud. It can be upside down.
    Same { is_turned: bool },
}

/// Makes noise less loud where there is no sound that hides it.
pub struct Filter {
    /// The bands it is for: how many there are, counted down from the last one.
    pub length: usize,
    pub is_down: bool,
    /// Sines, in parts of 2^30.
    pub values: Vec<i64>,
}

pub struct Side {
    pub frame: Frame,
    /// For all bands of all groups: what they are, and how loud.
    pub uses: Vec<Use>,
    pub factors: Vec<i32>,
    /// Places of lines, with how much more they have.
    pub pulses: Vec<(usize, i32)>,
    /// For each of the short ones, or for the long one.
    pub filters: Vec<Vec<Filter>>,
}

impl Side {
    /// `frame` is there if two channels have the same.
    pub fn read(
        bits: &mut Bits,
        setup: &Setup,
        frame: Option<&Frame>,
    ) -> Result<Self, &'static str> {
        let gain = bits.take(8) as i32;
        let frame = match frame {
            Some(frame) => frame.clone(),
            None => Frame::read(bits, setup)?,
        };
        let uses = read_uses(bits, &frame)?;
        let factors = read_factors(bits, gain, &uses)?;
        let is_short = frame.kind == Kind::Short;
        let mut pulses = Vec::new();
        if bits.is_set() {
            let count = bits.take(2) + 1;
            let band = bits.take(6);
            let mut place = usize::from(*frame.bands.get(band).ok_or("a frame is damaged")?);
            for _ in 0..count {
                place += bits.take(5);
                pulses.push((place, bits.take(4) as i32));
            }
            if is_short || place >= LINES {
                return Err("a frame is damaged");
            }
        }
        let mut filters = Vec::new();
        if bits.is_set() {
            for _ in 0..if is_short { 8 } else { 1 } {
                filters.push(read_filters(bits, is_short));
            }
        }
        if bits.is_set() {
            return Err("it is an uncommon kind of AAC");
        }
        Ok(Self {
            frame,
            uses,
            factors,
            pulses,
            filters,
        })
    }
}

fn read_uses(bits: &mut Bits, frame: &Frame) -> Result<Vec<Use>, &'static str> {
    let size = if frame.kind == Kind::Short { 3 } else { 5 };
    let mut uses = Vec::new();
    for group in 1..=frame.groups.len() {
        while uses.len() < group * frame.count {
            let what = match bits.take(4) {
                0 => Use::Nothing,
                12 => return Err("a frame is damaged"),
                13 => Use::Noise,
                14 => Use::Same { is_turned: true },
                15 => Use::Same { is_turned: false },
                book => Use::Book(book as u8),
            };
            let mut count = 0;
            loop {
                let more = bits.take(size);
                count += more;
                if more < (1 << size) - 1 {
                    break;
                }
            }
            if uses.len() + count > group * frame.count || bits.is_over() {
                return Err("a frame is damaged");
            }
            uses.resize(uses.len() + count, what);
        }
    }
    Ok(uses)
}

/// How loud bands are. Each is written as the change from the last one of its kind.
fn read_factors(bits: &mut Bits, gain: i32, uses: &[Use]) -> Result<Vec<i32>, &'static str> {
    let (mut sound, mut noise, mut same) = (gain, gain - 90, 0);
    let mut is_first_noise = true;
    let mut factors = Vec::with_capacity(uses.len());
    for what in uses {
        let mut change = || super::lines::louder(bits);
        factors.push(match what {
            Use::Nothing => 0,
            Use::Book(_) => {
                sound += change();
                if !(0..256).contains(&sound) {
                    return Err("a frame is damaged");
                }
                sound
            }
            Use::Noise => {
                noise += if is_first_noise {
                    bits.take(9) as i32 - 256
                } else {
                    change()
                };
                is_first_noise = false;
                noise = noise.clamp(-400, 400);
                noise
            }
            Use::Same { .. } => {
                same = (same + change()).clamp(-400, 400);
                same
            }
        });
    }
    Ok(factors)
}

fn read_filters(bits: &mut Bits, is_short: bool) -> Vec<Filter> {
    let (count_size, length_size, order_size) = if is_short { (1, 4, 3) } else { (2, 6, 5) };
    let count = bits.take(count_size);
    if count == 0 {
        return Vec::new();
    }
    let size = 3 + bits.take(1);
    let mut filters = Vec::new();
    for _ in 0..count {
        let (length, order) = (bits.take(length_size), bits.take(order_size));
        let mut filter = Filter {
            length,
            is_down: false,
            values: Vec::new(),
        };
        if order > 0 {
            filter.is_down = bits.is_set();
            let written = size - bits.take(1);
            for _ in 0..order {
                let value = bits.take(written) as i64;
                let value = if value >> (written - 1) != 0 {
                    value - (1 << written)
                } else {
                    value
                };
                // The steps are a bit different on both sides of zero.
                let whole = (1 << size) - if value < 0 { -1 } else { 1 };
                filter
                    .values
                    .push(crate::sound::waves::sine(value, 2 * whole));
            }
        }
        filters.push(filter);
    }
    filters
}
