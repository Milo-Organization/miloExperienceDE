//! Unpacks what servers send in the gzip format, as in RFC 1951 and RFC 1952. Pages
//! are three or four times smaller that way.

use alloc::vec::Vec;

const DAMAGED: &str = "the answer is damaged";
const TOO_LARGE: &str = "it is too large";

/// Codes up to this many bits take one look at a table.
const QUICK: u32 = 10;
/// The longest codes.
const LONGEST: usize = 15;

type Result<T> = core::result::Result<T, &'static str>;

struct Bits<'a> {
    data: &'a [u8],
    /// Bits that were taken from the data but not used yet, the next one lowest.
    held: u64,
    count: u32,
    /// How many bits at the end are not really there.
    missing: u32,
}

impl Bits<'_> {
    /// Makes sure that at least 32 bits are there.
    fn fill(&mut self) {
        while self.count <= 56 {
            let byte = match self.data.split_first() {
                Some((&byte, rest)) => {
                    self.data = rest;
                    byte
                }
                None => {
                    self.missing += 8;
                    0
                }
            };
            self.held |= u64::from(byte) << self.count;
            self.count += 8;
        }
    }

    fn skip(&mut self, count: u32) {
        self.held >>= count;
        self.count -= count;
    }

    fn take(&mut self, count: u32) -> usize {
        if self.count < count {
            self.fill();
        }
        let value = self.held & ((1 << count) - 1);
        self.skip(count);
        value as usize
    }

    /// Have more bits been used than there were?
    fn is_over(&self) -> bool {
        self.missing > self.count
    }
}

/// Codes where the usual symbols have the short ones.
struct Codes {
    /// The symbol and the length for all codes that are short enough.
    quick: Vec<(u16, u8)>,
    /// How many codes there are of each length, and all symbols in their order.
    counts: [u16; LONGEST + 1],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8]) -> Result<Self> {
        let mut counts = [0; LONGEST + 1];
        for &length in lengths {
            counts[usize::from(length)] += 1;
        }
        counts[0] = 0;
        let mut starts = [0; LONGEST + 2];
        let mut left = 1i32;
        for length in 1..=LONGEST {
            left = left * 2 - i32::from(counts[length]);
            if left < 0 {
                return Err(DAMAGED);
            }
            starts[length + 1] = starts[length] + counts[length];
        }
        let mut symbols = alloc::vec![0; lengths.len()];
        for (symbol, &length) in lengths
            .iter()
            .enumerate()
            .filter(|(_, length)| **length > 0)
        {
            let place = &mut starts[usize::from(length)];
            symbols[usize::from(*place)] = symbol as u16;
            *place += 1;
        }
        let mut quick = alloc::vec![(0, 0); 1 << QUICK];
        let (mut code, mut place) = (0u32, 0);
        for length in 1..=QUICK {
            for _ in 0..counts[length as usize] {
                // Codes come with their highest bit first, unlike everything else.
                let first = code.reverse_bits() >> (32 - length);
                for more in 0..1 << (QUICK - length) {
                    quick[(first | more << length) as usize] = (symbols[place], length as u8);
                }
                code += 1;
                place += 1;
            }
            code <<= 1;
        }
        Ok(Self {
            quick,
            counts,
            symbols,
        })
    }

    fn read(&self, bits: &mut Bits) -> Result<usize> {
        if bits.count < LONGEST as u32 {
            bits.fill();
        }
        let (symbol, length) = self.quick[(bits.held & ((1 << QUICK) - 1)) as usize];
        if length > 0 {
            bits.skip(u32::from(length));
            return Ok(usize::from(symbol));
        }
        let (mut code, mut first, mut place) = (0, 0, 0);
        for length in 1..=LONGEST {
            code |= (bits.held >> (length - 1) & 1) as u32;
            let count = u32::from(self.counts[length]);
            if code < first + count {
                bits.skip(length as u32);
                return Ok(usize::from(self.symbols[(place + code - first) as usize]));
            }
            place += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(DAMAGED)
    }
}

/// The first value of each code for a length or a distance, and how many bits follow.
const LENGTHS: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
const DISTANCES: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// Reads the codes of a part that brings its own.
fn read_codes(bits: &mut Bits) -> Result<(Codes, Codes)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let (symbols, distances) = (bits.take(5) + 257, bits.take(5) + 1);
    let count = bits.take(4) + 4;
    let mut lengths = [0; 19];
    for &place in &ORDER[..count] {
        lengths[place] = bits.take(3) as u8;
    }
    let codes = Codes::new(&lengths)?;
    let mut lengths = [0u8; 320];
    let mut place = 0;
    while place < symbols + distances {
        let symbol = codes.read(bits)?;
        let (value, count) = match symbol {
            16 if place > 0 => (lengths[place - 1], 3 + bits.take(2)),
            16 => return Err(DAMAGED),
            17 => (0, 3 + bits.take(3)),
            18 => (0, 11 + bits.take(7)),
            length => (length as u8, 1),
        };
        if place + count > symbols + distances {
            return Err(DAMAGED);
        }
        lengths[place..place + count].fill(value);
        place += count;
    }
    let (symbols, rest) = lengths.split_at(symbols);
    Ok((Codes::new(symbols)?, Codes::new(&rest[..distances])?))
}

/// The codes for parts that do not bring their own.
fn usual_codes() -> Result<(Codes, Codes)> {
    let mut lengths = [8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    Ok((Codes::new(&lengths)?, Codes::new(&[5; 30])?))
}

fn inflate(bits: &mut Bits, out: &mut Vec<u8>, most: usize) -> Result<()> {
    loop {
        let is_last = bits.take(1) == 1;
        let (symbols, distances) = match bits.take(2) {
            0 => {
                copy(bits, out, most)?;
                if is_last {
                    return Ok(());
                }
                continue;
            }
            1 => usual_codes()?,
            2 => read_codes(bits)?,
            _ => return Err(DAMAGED),
        };
        loop {
            let symbol = symbols.read(bits)?;
            if symbol < 256 {
                out.push(symbol as u8);
                continue;
            }
            if symbol == 256 {
                break;
            }
            if bits.is_over() {
                return Err(DAMAGED);
            }
            let &(length, more) = LENGTHS.get(symbol - 257).ok_or(DAMAGED)?;
            let length = usize::from(length) + bits.take(u32::from(more));
            let &(distance, more) = DISTANCES.get(distances.read(bits)?).ok_or(DAMAGED)?;
            let distance = usize::from(distance) + bits.take(u32::from(more));
            let start = out.len().checked_sub(distance).ok_or(DAMAGED)?;
            if out.len() + length > most {
                return Err(TOO_LARGE);
            }
            if distance >= length {
                out.extend_from_within(start..start + length);
            } else {
                // What this adds can already be part of what it copies.
                (start..start + length).for_each(|place| out.push(out[place]));
            }
        }
        if bits.is_over() || out.len() > most {
            return Err(if bits.is_over() { DAMAGED } else { TOO_LARGE });
        }
        if is_last {
            return Ok(());
        }
    }
}

/// A part that is not packed at all. It starts at a whole byte.
fn copy(bits: &mut Bits, out: &mut Vec<u8>, most: usize) -> Result<()> {
    bits.skip(bits.count % 8);
    let (length, check) = (bits.take(16), bits.take(16));
    if length != !check & 0xFFFF {
        return Err(DAMAGED);
    }
    if out.len() + length > most {
        return Err(TOO_LARGE);
    }
    for _ in 0..length {
        out.push(bits.take(8) as u8);
    }
    if bits.is_over() { Err(DAMAGED) } else { Ok(()) }
}

/// Unpacks a whole file. It can be at most this large then.
pub fn unpack(file: &[u8], most: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = file;
    // There can be several, one after the other.
    while let [0x1F, 0x8B, 8, flags, _, _, _, _, _, _, after @ ..] = rest {
        let mut after = after;
        if flags & 4 != 0 {
            let (length, more) = after.split_first_chunk().ok_or(DAMAGED)?;
            after = more
                .get(usize::from(u16::from_le_bytes(*length))..)
                .ok_or(DAMAGED)?;
        }
        // A name and a comment, both with a zero at the end.
        for flag in [8, 16] {
            if flags & flag != 0 {
                let end = after.iter().position(|&byte| byte == 0).ok_or(DAMAGED)?;
                after = &after[end + 1..];
            }
        }
        if flags & 2 != 0 {
            after = after.get(2..).ok_or(DAMAGED)?;
        }
        let mut bits = Bits {
            data: after,
            held: 0,
            count: 0,
            missing: 0,
        };
        out.reserve((after.len() * 4).min(most));
        inflate(&mut bits, &mut out, most)?;
        // Whole bytes that were held but not used, and the sums at the end.
        let unused = (bits.count.saturating_sub(bits.missing) / 8) as usize;
        let start = after.len() - bits.data.len() - unused;
        rest = after.get(start + 8..).unwrap_or(&[]);
    }
    if rest.len() == file.len() && !file.is_empty() {
        return Err(DAMAGED);
    }
    Ok(out)
}
