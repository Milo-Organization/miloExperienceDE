//! Turns 64 frequencies into 64 brightnesses, in whole numbers. This is the
//! well known accurate method of Loeffler, Ligtenberg and Moschytz, as in
//! libjpeg.

/// Constants are stored with this many bits after the point.
const BITS: u32 = 13;
/// Extra bits that the first pass keeps.
const PASS: u32 = 2;

const FIX_0_298: i32 = 2446;
const FIX_0_390: i32 = 3196;
const FIX_0_541: i32 = 4433;
const FIX_0_765: i32 = 6270;
const FIX_0_899: i32 = 7373;
const FIX_1_175: i32 = 9633;
const FIX_1_501: i32 = 12299;
const FIX_1_847: i32 = 15137;
const FIX_1_961: i32 = 16069;
const FIX_2_053: i32 = 16819;
const FIX_2_562: i32 = 20995;
const FIX_3_072: i32 = 25172;

/// One row or column. The results are still to be shifted down.
fn line(x: [i32; 8]) -> [i32; 8] {
    let z = (x[2] + x[6]) * FIX_0_541;
    let two = z - x[6] * FIX_1_847;
    let three = z + x[2] * FIX_0_765;
    let zero = (x[0] + x[4]) << BITS;
    let one = (x[0] - x[4]) << BITS;
    let even = [zero + three, one + two, one - two, zero - three];

    let (a, b, c, d) = (x[7], x[5], x[3], x[1]);
    let z1 = -(a + d) * FIX_0_899;
    let z2 = -(b + c) * FIX_2_562;
    let z5 = (a + c + b + d) * FIX_1_175;
    let z3 = z5 - (a + c) * FIX_1_961;
    let z4 = z5 - (b + d) * FIX_0_390;
    let a = a * FIX_0_298 + z1 + z3;
    let b = b * FIX_2_053 + z2 + z4;
    let c = c * FIX_3_072 + z2 + z3;
    let d = d * FIX_1_501 + z1 + z4;
    let odd = [d, c, b, a];

    let mut out = [0; 8];
    for i in 0..4 {
        out[i] = even[i] + odd[i];
        out[7 - i] = even[i] - odd[i];
    }
    out
}

fn descale(value: i32, bits: u32) -> i32 {
    (value + (1 << (bits - 1))) >> bits
}

/// Writes the block of `numbers`, multiplied by `quant`, as 8 rows of 8 bytes
/// that are `stride` apart. The values are limited on the way, so that no file
/// can make the math run over.
pub fn transform(numbers: &[i16; 64], quant: &[u16; 64], to: &mut [u8], stride: usize) {
    let mut middle = [0i32; 64];
    for column in 0..8 {
        let x: [i32; 8] = core::array::from_fn(|row| {
            let i = row * 8 + column;
            (i32::from(numbers[i]).saturating_mul(i32::from(quant[i]))).clamp(-4095, 4095)
        });
        if x[1..].iter().all(|&value| value == 0) {
            for row in 0..8 {
                middle[row * 8 + column] = x[0] << PASS;
            }
            continue;
        }
        let out = line(x);
        for row in 0..8 {
            middle[row * 8 + column] = descale(out[row], BITS - PASS).clamp(-16383, 16383);
        }
    }
    for row in 0..8 {
        let out = line(core::array::from_fn(|column| middle[row * 8 + column]));
        let Some(target) = to.get_mut(row * stride..row * stride + 8) else {
            return;
        };
        for (pixel, value) in target.iter_mut().zip(out) {
            *pixel = (descale(value, BITS + PASS + 3) + 128).clamp(0, 255) as u8;
        }
    }
}
