//! The few functions for numbers that colors and drawings need. Programs here have
//! no library for these.

/// The largest whole number that is not above this one.
pub fn floor(x: f32) -> i32 {
    let whole = x as i32;
    if (whole as f32) > x { whole - 1 } else { whole }
}

pub fn round(x: f32) -> i32 {
    floor(x + 0.5)
}

pub fn ceil(x: f32) -> i32 {
    -floor(-x)
}

/// Two to the power of `x`.
fn power_of_two(x: f32) -> f32 {
    let x = x.clamp(-120.0, 120.0);
    let whole = floor(x);
    let part = (x - whole as f32) * core::f32::consts::LN_2;
    // The first parts of the series are enough between zero and one.
    let mut sum = 1.0;
    let mut term = 1.0;
    for n in 1..8 {
        term *= part / n as f32;
        sum += term;
    }
    sum * f32::from_bits(((whole + 127) as u32) << 23)
}

/// The power of two that gives `x`, which has to be above zero.
fn logarithm(x: f32) -> f32 {
    let bits = x.to_bits();
    let whole = (bits >> 23) as i32 - 127;
    let part = f32::from_bits(bits & 0x007F_FFFF | 127 << 23);
    // For numbers between one and two.
    let t = (part - 1.0) / (part + 1.0);
    let square = t * t;
    let mut sum = 0.0;
    let mut term = t;
    for n in 0..8 {
        sum += term / (2 * n + 1) as f32;
        term *= square;
    }
    whole as f32 + 2.0 * sum * core::f32::consts::LOG2_E
}

pub fn power(x: f32, to: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    power_of_two(logarithm(x) * to)
}

pub fn root(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let guess = f32::from_bits((x.to_bits() >> 1) + 0x1FBD_1DF5);
    let better = (guess + x / guess) / 2.0;
    (better + x / better) / 2.0
}

pub fn cube_root(x: f32) -> f32 {
    if x < 0.0 {
        -power(-x, 1.0 / 3.0)
    } else {
        power(x, 1.0 / 3.0)
    }
}

/// The sine of an angle in degrees.
pub fn sine(degrees: f32) -> f32 {
    let turns = degrees / 360.0;
    let mut x = (turns - floor(turns) as f32) * 360.0;
    let sign = if x >= 180.0 {
        x -= 180.0;
        -1.0
    } else {
        1.0
    };
    if x > 90.0 {
        x = 180.0 - x;
    }
    let x = x * core::f32::consts::PI / 180.0;
    let square = x * x;
    let part = 1.0 - square / 72.0;
    let part = 1.0 - square / 42.0 * part;
    let part = 1.0 - square / 20.0 * part;
    sign * x * (1.0 - square / 6.0 * part)
}

pub fn cosine(degrees: f32) -> f32 {
    sine(degrees + 90.0)
}

/// The angle in degrees that a point is at, seen from the middle.
pub fn angle(y: f32, x: f32) -> f32 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let (small, large) = if x.abs() < y.abs() {
        (x.abs(), y.abs())
    } else {
        (y.abs(), x.abs())
    };
    let t = small / large;
    let square = t * t;
    let series = [
        0.999_997_7,
        -0.332_623_9,
        0.193_543_46,
        -0.116_432_87,
        0.052_647_35,
        -0.011_719_135,
    ];
    let mut sum = 0.0;
    for factor in series.iter().rev() {
        sum = sum * square + factor;
    }
    let mut result = t * sum * 180.0 / core::f32::consts::PI;
    if x.abs() < y.abs() {
        result = 90.0 - result;
    }
    if x < 0.0 {
        result = 180.0 - result;
    }
    if y < 0.0 { -result } else { result }
}
