//! The start of a slice, which is a part of a picture.

use super::bits::Bits;
use super::sets::{Film, Order, Style};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Stands for itself.
    Own,
    /// Its blocks can come from another picture.
    Single,
    /// Its blocks can come from two others.
    Double,
}

/// What to do with the pictures that others are made of.
#[derive(Clone, Copy, Debug)]
pub enum Mark {
    ForgetShort(u32),
    ForgetLong(u32),
    /// Keeps a picture for long, with a new number.
    MakeLong(u32, u32),
    MostLong(u32),
    ForgetAll,
    /// Keeps this one for long.
    KeepLong(u32),
}

/// Another order for the pictures to choose from.
#[derive(Clone, Copy, Debug)]
pub enum Change {
    Back(u32),
    Forward(u32),
    Long(u32),
}

/// The factor and what to add, for one kind of color.
pub type Weight = (i32, i32);

#[derive(Clone, Default)]
pub struct Weights {
    /// How far to shift, for light and for color.
    pub shifts: [u32; 2],
    /// For both lists, by picture and then by the kind of color.
    pub all: [Vec<[Weight; 3]>; 2],
}

pub struct Header {
    pub first: usize,
    pub kind: Kind,
    pub number: u32,
    /// Nothing before this picture matters for those after it.
    pub is_start: bool,
    pub is_reference: bool,
    pub order: u32,
    pub order_steps: i32,
    pub is_direct_spatial: bool,
    pub choices: [usize; 2],
    pub changes: [Vec<Change>; 2],
    pub weights: Option<Weights>,
    pub marks: Vec<Mark>,
    pub is_long: bool,
    /// Which of the start values the arithmetic coder uses.
    pub table: usize,
    pub quant: i32,
    /// 0 for all edges, 1 for none, and 2 for those inside of the slice.
    pub smoothing: u32,
    pub smooth_offsets: [i32; 2],
}

/// The number of the style that a slice needs. That is almost at its start.
pub fn style_of(data: &[u8]) -> usize {
    let mut bits = Bits::new(data);
    bits.number();
    bits.number();
    bits.number() as usize
}

impl Header {
    /// `part` is the byte in front of the slice.
    pub fn read(
        bits: &mut Bits,
        part: u8,
        film: &Film,
        style: &Style,
    ) -> Result<Self, &'static str> {
        let first = bits.number() as usize;
        let kind = match bits.number() % 5 {
            0 => Kind::Single,
            1 => Kind::Double,
            2 => Kind::Own,
            _ => return Err("it switches between streams"),
        };
        // The number of its style, which `style_of` has found already.
        bits.number();
        let mut header = Self {
            first,
            kind,
            number: bits.read(film.number_bits),
            is_start: part & 31 == 5,
            is_reference: part & 0x60 != 0,
            order: 0,
            order_steps: 0,
            is_direct_spatial: false,
            choices: style.choices,
            changes: [Vec::new(), Vec::new()],
            weights: None,
            marks: Vec::new(),
            is_long: false,
            table: 0,
            quant: 0,
            smoothing: 0,
            smooth_offsets: [0; 2],
        };
        if header.is_start {
            bits.number();
        }
        match &film.order {
            Order::Written { bits: count } => {
                header.order = bits.read((*count).min(16));
                if style.has_order_change {
                    header.order_steps = bits.signed();
                }
            }
            Order::Steps { is_always_zero, .. } if !is_always_zero => {
                header.order_steps = bits.signed();
                if style.has_order_change {
                    bits.signed();
                }
            }
            _ => {}
        }
        if style.has_repeats && bits.number() > 0 {
            return Err("it is there twice");
        }
        header.read_choices(bits)?;
        let is_weighted = match kind {
            Kind::Own => false,
            Kind::Single => style.has_weights,
            Kind::Double => style.double_weights == 1,
        };
        if is_weighted {
            header.weights = Some(header.read_weights(bits));
        }
        if header.is_reference {
            header.read_marks(bits);
        }
        if style.is_arithmetic && kind != Kind::Own {
            header.table = bits.number().min(2) as usize + 1;
        }
        header.quant = style.quant + bits.signed();
        if style.has_smoothing {
            header.smoothing = bits.number();
            if header.smoothing != 1 {
                header.smooth_offsets = [0; 2].map(|_| (2 * bits.signed()).clamp(-12, 12));
            }
        }
        if bits.is_over() || !(0..52).contains(&header.quant) {
            return Err("a slice is damaged");
        }
        Ok(header)
    }

    fn read_choices(&mut self, bits: &mut Bits) -> Result<(), &'static str> {
        let lists = match self.kind {
            Kind::Own => 0,
            Kind::Single => 1,
            Kind::Double => 2,
        };
        if self.kind == Kind::Double {
            self.is_direct_spatial = bits.flag();
        }
        if lists > 0 && bits.flag() {
            for count in &mut self.choices[..lists] {
                *count = bits.number() as usize + 1;
            }
        }
        if self.choices.iter().any(|&count| count > 32) {
            return Err("a slice is damaged");
        }
        self.choices[lists..].fill(0);
        for changes in &mut self.changes[..lists] {
            if !bits.flag() {
                continue;
            }
            loop {
                let change = match bits.number() {
                    0 => Change::Back(bits.number().wrapping_add(1)),
                    1 => Change::Forward(bits.number().wrapping_add(1)),
                    2 => Change::Long(bits.number()),
                    _ => break,
                };
                if changes.len() > 32 {
                    return Err("a slice is damaged");
                }
                changes.push(change);
            }
        }
        Ok(())
    }

    fn read_weights(&self, bits: &mut Bits) -> Weights {
        let shifts = [0; 2].map(|_| bits.number().min(7));
        let mut weights = Weights {
            shifts,
            ..Weights::default()
        };
        for (list, &count) in weights.all.iter_mut().zip(&self.choices) {
            for _ in 0..count {
                let mut own = [shifts[0], shifts[1], shifts[1]].map(|shift| (1 << shift, 0));
                if bits.flag() {
                    own[0] = (bits.signed(), bits.signed());
                }
                if bits.flag() {
                    own[1] = (bits.signed(), bits.signed());
                    own[2] = (bits.signed(), bits.signed());
                }
                list.push(own.map(|(factor, more)| (factor.clamp(-128, 128), more)));
            }
        }
        weights
    }

    fn read_marks(&mut self, bits: &mut Bits) {
        if self.is_start {
            bits.flag();
            self.is_long = bits.flag();
            return;
        }
        if !bits.flag() {
            return;
        }
        while self.marks.len() < 64 {
            self.marks.push(match bits.number() {
                1 => Mark::ForgetShort(bits.number().wrapping_add(1)),
                2 => Mark::ForgetLong(bits.number()),
                3 => Mark::MakeLong(bits.number().wrapping_add(1), bits.number()),
                4 => Mark::MostLong(bits.number()),
                5 => Mark::ForgetAll,
                6 => Mark::KeepLong(bits.number()),
                _ => break,
            });
        }
    }
}
