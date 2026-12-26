//! Turns the numbers of a block back into differences between pixels.

/// The order in which the numbers of a block are written, from rough to fine.
pub const ZIGZAG: [u8; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
#[rustfmt::skip]
pub const WIDE_ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
    20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58,
    59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Adds a difference to a pixel.
fn add(pixel: &mut u8, difference: i32) {
    *pixel = (i32::from(*pixel) + difference).clamp(0, 255) as u8;
}

/// Adds a block of 4 by 4 pixels, and leaves zeros.
pub fn small(block: &mut [i32; 16], pixels: &mut [u8], stride: usize) {
    let step = |one: i32, two: i32, three: i32, four: i32| {
        let (sum, rest) = (one.wrapping_add(three), one.wrapping_sub(three));
        let (less, more) = ((two >> 1).wrapping_sub(four), two.wrapping_add(four >> 1));
        [
            sum.wrapping_add(more),
            rest.wrapping_add(less),
            rest.wrapping_sub(less),
            sum.wrapping_sub(more),
        ]
    };
    block[0] = block[0].wrapping_add(32);
    for row in block.as_chunks_mut::<4>().0 {
        *row = step(row[0], row[1], row[2], row[3]);
    }
    let columns: [[i32; 4]; 4] =
        core::array::from_fn(|x| step(block[x], block[x + 4], block[x + 8], block[x + 12]));
    for (y, row) in pixels.chunks_mut(stride).take(4).enumerate() {
        for (pixel, column) in row.iter_mut().zip(&columns) {
            add(pixel, column[y] >> 6);
        }
    }
    *block = [0; 16];
}

/// The same if there is only the first number, which is the same for all pixels.
pub fn flat(value: &mut i32, pixels: &mut [u8], stride: usize, size: usize) {
    let difference = value.wrapping_add(32) >> 6;
    *value = 0;
    for row in pixels.chunks_mut(stride).take(size) {
        row[..size]
            .iter_mut()
            .for_each(|pixel| add(pixel, difference));
    }
}

/// One direction of a block of 8 by 8.
fn wide_step(line: [i32; 8]) -> [i32; 8] {
    let line = line.map(core::num::Wrapping);
    let (a0, a2) = (line[0] + line[4], line[0] - line[4]);
    let a4 = (line[2] >> 1) - line[6];
    let a6 = line[2] + (line[6] >> 1);
    let (b0, b2, b4, b6) = (a0 + a6, a2 + a4, a2 - a4, a0 - a6);
    let a1 = line[5] - line[3] - line[7] - (line[7] >> 1);
    let a3 = line[1] + line[7] - line[3] - (line[3] >> 1);
    let a5 = line[7] - line[1] + line[5] + (line[5] >> 1);
    let a7 = line[3] + line[5] + line[1] + (line[1] >> 1);
    let (b1, b7) = (a1 + (a7 >> 2), a7 - (a1 >> 2));
    let (b3, b5) = (a3 + (a5 >> 2), (a3 >> 2) - a5);
    [
        b0 + b7,
        b2 + b5,
        b4 + b3,
        b6 + b1,
        b6 - b1,
        b4 - b3,
        b2 - b5,
        b0 - b7,
    ]
    .map(|value| value.0)
}

/// Adds a block of 8 by 8 pixels, and leaves zeros.
pub fn wide(block: &mut [i32; 64], pixels: &mut [u8], stride: usize) {
    block[0] = block[0].wrapping_add(32);
    for row in block.as_chunks_mut::<8>().0 {
        // Most rows have nothing.
        if row.iter().any(|&value| value != 0) {
            *row = wide_step(*row);
        }
    }
    let columns: [[i32; 8]; 8] =
        core::array::from_fn(|x| wide_step(core::array::from_fn(|y| block[y * 8 + x])));
    for (y, row) in pixels.chunks_mut(stride).take(8).enumerate() {
        for (pixel, column) in row.iter_mut().zip(&columns) {
            add(pixel, column[y] >> 6);
        }
    }
    *block = [0; 64];
}

/// The averages of the 16 small blocks of a large one, which are written apart.
pub fn averages(block: &mut [i32; 16], factor: u32, quant: i32) {
    let step = |one: i32, two: i32, three: i32, four: i32| {
        let (sum, rest) = (one.wrapping_add(two), one.wrapping_sub(two));
        let (sum_two, rest_two) = (three.wrapping_add(four), three.wrapping_sub(four));
        [
            sum.wrapping_add(sum_two),
            sum.wrapping_sub(sum_two),
            rest.wrapping_sub(rest_two),
            rest.wrapping_add(rest_two),
        ]
    };
    for row in block.as_chunks_mut::<4>().0 {
        *row = step(row[0], row[1], row[2], row[3]);
    }
    for x in 0..4 {
        let column = step(block[x], block[x + 4], block[x + 8], block[x + 12]);
        for (y, value) in column.into_iter().enumerate() {
            let value = value.wrapping_mul(factor as i32);
            block[y * 4 + x] = if quant >= 36 {
                value << (quant / 6 - 6)
            } else {
                value.wrapping_add(1 << (5 - quant / 6)) >> (6 - quant / 6)
            };
        }
    }
}

/// The same for the four blocks of a color.
pub fn color_averages(block: [i32; 4], factor: u32, quant: i32) -> [i32; 4] {
    let [one, two, three, four] = block.map(core::num::Wrapping);
    let all = [
        one + two + three + four,
        one - two + three - four,
        one + two - three - four,
        one - two - three + four,
    ];
    all.map(|value| value.0.wrapping_mul(factor as i32) << (quant / 6) >> 5)
}
