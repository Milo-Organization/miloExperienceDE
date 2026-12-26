//! Reads single bits and the short numbers that are made of them.

use alloc::vec::Vec;

/// Takes out the bytes that are only there so that nothing looks like the start of
/// another part.
pub fn unpack(data: &[u8]) -> Vec<u8> {
    let mut whole = Vec::with_capacity(data.len());
    let mut rest = data;
    // Three is only extra after two zeros.
    while let Some(at) = rest.windows(3).position(|bytes| *bytes == [0, 0, 3]) {
        whole.extend_from_slice(&rest[..at + 2]);
        rest = &rest[at + 3..];
    }
    whole.extend_from_slice(rest);
    whole
}

#[derive(Clone)]
pub struct Bits<'a> {
    pub data: &'a [u8],
    /// The next bit.
    pub place: usize,
    /// Where the last bit that is one is. It only marks the end.
    end: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let last = data.iter().rposition(|&byte| byte != 0);
        let end = last.map_or(0, |at| at * 8 + 7 - data[at].trailing_zeros() as usize);
        Self {
            data,
            place: 0,
            end,
        }
    }

    /// The next 32 bits. There are zeros after the end.
    pub fn peek(&self) -> u32 {
        let at = self.place / 8;
        let word = match self.data.get(at..at + 8) {
            Some(bytes) => u64::from_be_bytes(bytes.try_into().unwrap_or([0; 8])),
            None => (at..at + 8).fold(0, |word, at| {
                word << 8 | u64::from(self.data.get(at).copied().unwrap_or(0))
            }),
        };
        (word << (self.place % 8) >> 32) as u32
    }

    /// Up to 32 bits.
    pub fn read(&mut self, count: u32) -> u32 {
        if count == 0 {
            return 0;
        }
        let bits = self.peek() >> (32 - count);
        self.place += count as usize;
        bits
    }

    pub fn flag(&mut self) -> bool {
        self.read(1) != 0
    }

    /// A number that is shorter the smaller it is.
    pub fn number(&mut self) -> u32 {
        let zeros = self.peek().leading_zeros();
        if zeros > 31 {
            // No number is that large, so this is damaged.
            self.place += 32;
            return u32::MAX;
        }
        self.place += zeros as usize;
        self.read(zeros + 1) - 1
    }

    /// The same for numbers that can be below zero.
    pub fn signed(&mut self) -> i32 {
        let number = self.number();
        let half = (number / 2 + number % 2) as i32;
        if number % 2 == 1 { half } else { -half }
    }

    /// Is there anything before the mark at the end?
    pub fn has_more(&self) -> bool {
        self.place < self.end
    }

    /// Has it read more than there is?
    pub fn is_over(&self) -> bool {
        self.place > self.data.len() * 8
    }
}
