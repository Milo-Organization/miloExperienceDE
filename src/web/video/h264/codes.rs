//! The codes of the simpler way to write the numbers of blocks. Each table has the codes in
//! the order of what they mean, and "-" stands for what cannot be.

/// Finds what a code means by how many zeros it starts with, and by the three bits after
/// the first one. That is enough for all codes here. Each place has the meaning and the
/// length, and codes that do not exist have no length.
pub struct Table([(u8, u8); 17 * 8]);

impl Table {
    const fn new(codes: &str) -> Self {
        let codes = codes.as_bytes();
        let mut table = [(0, 0); 17 * 8];
        let (mut at, mut meaning) = (0, 0);
        while at < codes.len() {
            let start = at;
            let (mut zeros, mut rest) = (0, 0);
            while at < codes.len() && codes[at] != b' ' {
                if codes[at] == b'0' && rest == 0 {
                    zeros += 1;
                } else {
                    rest = rest * 2 + (codes[at] - b'0') as usize;
                }
                at += 1;
            }
            let length = at - start;
            if codes[start] != b'-' {
                let (first, count) = if rest == 0 {
                    // Only zeros, so more of them can follow.
                    (zeros * 8, (17 - zeros) * 8)
                } else {
                    let more = 3 - (length - zeros - 1);
                    (zeros * 8 + ((rest << more) & 7), 1 << more)
                };
                let mut place = first;
                while place < first + count {
                    table[place] = (meaning, length as u8);
                    place += 1;
                }
            }
            meaning += 1;
            at += 1;
        }
        Self(table)
    }

    /// `bits` are the next 32 bits. Returns what they mean, and how many of them.
    pub fn find(&self, bits: u32) -> (u8, u8) {
        let zeros = bits.leading_zeros().min(16);
        let rest = (bits << zeros << 1) >> 29;
        self.0[(zeros * 8 + rest) as usize]
    }
}

/// How many numbers a block has, and how many of them are ones at the end: four codes for
/// each count, from zero ones to three. The first three tables are for neighbors with more
/// and more numbers, and the last one is for the averages of colors.
pub static COUNTS: [Table; 4] = [
    Table::new(
        "1 - - - 000101 01 - - 00000111 000100 001 - 000000111 00000110 0000101 00011 0000000111 \
     000000110 00000101 000011 00000000111 0000000110 000000101 0000100 0000000001111 \
     00000000110 0000000101 00000100 0000000001011 0000000001110 00000000101 000000100 \
     0000000001000 0000000001010 0000000001101 0000000100 00000000001111 00000000001110 \
     0000000001001 00000000100 00000000001011 00000000001010 00000000001101 0000000001100 \
     000000000001111 000000000001110 00000000001001 00000000001100 000000000001011 \
     000000000001010 000000000001101 00000000001000 0000000000001111 000000000000001 \
     000000000001001 000000000001100 0000000000001011 0000000000001110 0000000000001101 \
     000000000001000 0000000000000111 0000000000001010 0000000000001001 0000000000001100 \
     0000000000000100 0000000000000110 0000000000000101 0000000000001000",
    ),
    Table::new(
        "11 - - - 001011 10 - - 000111 00111 011 - 0000111 001010 001001 0101 00000111 000110 \
     000101 0100 00000100 0000110 0000101 00110 000000111 00000110 00000101 001000 \
     00000001111 000000110 000000101 000100 00000001011 00000001110 00000001101 0000100 \
     000000001111 00000001010 00000001001 000000100 000000001011 000000001110 000000001101 \
     00000001100 000000001000 000000001010 000000001001 00000001000 0000000001111 \
     0000000001110 0000000001101 000000001100 0000000001011 0000000001010 0000000001001 \
     0000000001100 0000000000111 00000000001011 0000000000110 0000000001000 00000000001001 \
     00000000001000 00000000001010 0000000000001 00000000000111 00000000000110 00000000000101 \
     00000000000100",
    ),
    Table::new(
        "1111 - - - 001111 1110 - - 001011 01111 1101 - 001000 01100 01110 1100 0001111 01010 \
     01011 1011 0001011 01000 01001 1010 0001001 001110 001101 1001 0001000 001010 001001 \
     1000 00001111 0001110 0001101 01101 00001011 00001110 0001010 001100 000001111 00001010 \
     00001101 0001100 000001011 000001110 00001001 00001100 000001000 000001010 000001101 \
     00001000 0000001101 000000111 000001001 000001100 0000001001 0000001100 0000001011 \
     0000001010 0000000101 0000001000 0000000111 0000000110 0000000001 0000000100 0000000011 \
     0000000010",
    ),
    Table::new(
        "01 - - - 000111 1 - - 000100 000110 001 - 000011 0000011 0000010 000101 000010 00000011 \
     00000010 0000000",
    ),
];

/// How many zeros are between the numbers, for one number, two, and so on.
pub static ZEROS: [Table; 15] = [
    Table::new(
        "1 011 010 0011 0010 00011 00010 000011 000010 0000011 0000010 00000011 00000010 \
     000000011 000000010 000000001",
    ),
    Table::new("111 110 101 100 011 0101 0100 0011 0010 00011 00010 000011 000010 000001 000000"),
    Table::new("0101 111 110 101 0100 0011 100 011 0010 00011 00010 000001 00001 000000"),
    Table::new("00011 111 0101 0100 110 101 100 0011 011 0010 00010 00001 00000"),
    Table::new("0101 0100 0011 111 110 101 100 011 0010 00001 0001 00000"),
    Table::new("000001 00001 111 110 101 100 011 010 0001 001 000000"),
    Table::new("000001 00001 101 100 011 11 010 0001 001 000000"),
    Table::new("000001 0001 00001 011 11 10 010 001 000000"),
    Table::new("000001 000000 0001 11 10 001 01 00001"),
    Table::new("00001 00000 001 11 10 01 0001"),
    Table::new("0000 0001 001 010 1 011"),
    Table::new("0000 0001 01 1 001"),
    Table::new("000 001 1 01"),
    Table::new("00 01 1"),
    Table::new("0 1"),
];

/// The same for the averages of colors.
pub static COLOR_ZEROS: [Table; 3] = [
    Table::new("1 01 001 000"),
    Table::new("1 01 00"),
    Table::new("1 0"),
];

/// How many zeros are in front of a number, by how many are left. The last table is for
/// seven and more.
pub static RUNS: [Table; 7] = [
    Table::new("1 0"),
    Table::new("1 01 00"),
    Table::new("11 10 01 00"),
    Table::new("11 10 01 001 000"),
    Table::new("11 10 011 010 001 000"),
    Table::new("11 000 001 011 010 101 100"),
    Table::new(
        "111 110 101 100 011 010 001 0001 00001 000001 0000001 00000001 000000001 0000000001 \
     00000000001",
    ),
];
