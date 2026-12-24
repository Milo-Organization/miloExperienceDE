//! The bits of a JPEG file and the Huffman codes in them.

/// Codes up to this long are found with one look at a table.
const FAST_BITS: u32 = 9;

/// One table of codes.
#[derive(Clone)]
pub struct Table {
    /// For the first bits of a code: its length in the upper byte and its value.
    /// Zero means that the code is longer.
    fast: [u16; 1 << FAST_BITS],
    /// The largest code of each length, or -1.
    most: [i32; 17],
    /// What to add to a code of a length to get its place in `values`.
    offset: [i32; 17],
    values: [u8; 256],
}

impl Table {
    /// `counts` says how many codes of each length from 1 to 16 there are.
    pub fn new(counts: &[u8], values: &[u8]) -> Result<Self, &'static str> {
        let mut table = Self {
            fast: [0; 1 << FAST_BITS],
            most: [-1; 17],
            offset: [0; 17],
            values: [0; 256],
        };
        if counts.len() != 16 || values.len() > 256 {
            return Err("damaged Huffman table");
        }
        table.values[..values.len()].copy_from_slice(values);
        let (mut code, mut place) = (0i32, 0usize);
        for length in 1..=16u32 {
            let count = counts[length as usize - 1] as usize;
            if code as usize + count > 1 << length || place + count > values.len() {
                return Err("damaged Huffman table");
            }
            table.offset[length as usize] = place as i32 - code;
            for _ in 0..count {
                if length <= FAST_BITS {
                    let start = (code as usize) << (FAST_BITS - length);
                    let entry = (length as u16) << 8 | u16::from(values[place]);
                    table.fast[start..start + (1 << (FAST_BITS - length))].fill(entry);
                }
                code += 1;
                place += 1;
            }
            if count > 0 {
                table.most[length as usize] = code - 1;
            }
            code <<= 1;
        }
        Ok(table)
    }
}

/// Reads the compressed bits of a scan. At a marker or at the end of the file
/// it goes on with zeros, and counts them.
pub struct Bits<'a> {
    data: &'a [u8],
    /// The next byte to take in.
    pub place: usize,
    /// The bits that are waiting, from the top down.
    buffer: u64,
    count: u32,
    /// How many made-up bits went into the buffer.
    padding: u32,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8], place: usize) -> Self {
        Self {
            data,
            place,
            buffer: 0,
            count: 0,
            padding: 0,
        }
    }

    fn refill(&mut self) {
        while self.count <= 56 {
            let mut byte = 0;
            match self.data.get(self.place) {
                Some(&0xFF) => {
                    if self.data.get(self.place + 1) == Some(&0) {
                        byte = 0xFF;
                        self.place += 2;
                    } else {
                        self.padding = self.padding.saturating_add(8);
                    }
                }
                Some(&value) => {
                    byte = value;
                    self.place += 1;
                }
                None => self.padding = self.padding.saturating_add(8),
            }
            self.buffer |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    /// Whether much more was read than the file has, so that going on is useless.
    pub fn is_spent(&self) -> bool {
        self.padding > self.count + 64
    }

    fn drop_bits(&mut self, count: u32) {
        self.buffer <<= count;
        self.count -= count;
    }

    /// The next `count` bits (at most 16) as a number.
    pub fn take(&mut self, count: u32) -> u32 {
        if count == 0 {
            return 0;
        }
        let count = count.min(16);
        if self.count < count {
            self.refill();
        }
        let value = (self.buffer >> (64 - count)) as u32;
        self.drop_bits(count);
        value
    }

    /// A number with a sign, stored the way JPEG does it.
    pub fn signed(&mut self, count: u32) -> i32 {
        let count = count.min(16);
        let value = self.take(count) as i32;
        if count > 0 && value < 1 << (count - 1) {
            value - (1 << count) + 1
        } else {
            value
        }
    }

    pub fn symbol(&mut self, table: &Table) -> Option<u8> {
        if self.count < 16 {
            self.refill();
        }
        let entry = table.fast[(self.buffer >> (64 - FAST_BITS)) as usize];
        if entry != 0 {
            self.drop_bits(u32::from(entry >> 8));
            return Some(entry as u8);
        }
        for length in FAST_BITS + 1..=16 {
            let code = (self.buffer >> (64 - length)) as i32;
            if code <= table.most[length as usize] {
                self.drop_bits(length);
                let place = code + table.offset[length as usize];
                return table.values.get(usize::try_from(place).ok()?).copied();
            }
        }
        None
    }

    /// Goes past the next restart marker and starts fresh after it. Returns
    /// whether there was one.
    pub fn restart(&mut self) -> bool {
        let mut place = self.place;
        while place + 1 < self.data.len() {
            if self.data[place] == 0xFF {
                let marker = self.data[place + 1];
                if (0xD0..=0xD7).contains(&marker) {
                    *self = Self::new(self.data, place + 2);
                    return true;
                }
                if marker != 0 && marker != 0xFF {
                    return false;
                }
            }
            place += 1;
        }
        false
    }
}
