//! Reads single bits.

pub struct Bits<'a> {
    data: &'a [u8],
    /// The number of the next bit.
    pub place: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, place: 0 }
    }

    /// After the end, there are only zeros.
    pub fn bit(&mut self) -> usize {
        let byte = self.data.get(self.place / 8).copied().unwrap_or(0);
        let bit = byte >> (7 - self.place % 8) & 1;
        self.place += 1;
        bit.into()
    }

    pub fn is_set(&mut self) -> bool {
        self.bit() != 0
    }

    pub fn take(&mut self, count: usize) -> usize {
        (0..count).fold(0, |value, _| value << 1 | self.bit())
    }

    /// Goes on with the next whole byte.
    pub fn align(&mut self) {
        self.place = self.place.next_multiple_of(8);
    }

    /// Has it read more than there is?
    pub fn is_over(&self) -> bool {
        self.place > self.data.len() * 8
    }
}
