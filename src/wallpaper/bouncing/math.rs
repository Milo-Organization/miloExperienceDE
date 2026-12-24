//! Lengths, directions and chance, in whole numbers.

/// A share of one, and the length of a direction.
pub const ONE: i64 = 1 << 16;

pub fn length(x: i64, y: i64) -> i64 {
    let square = x
        .unsigned_abs()
        .saturating_mul(x.unsigned_abs())
        .saturating_add(y.unsigned_abs().saturating_mul(y.unsigned_abs()));
    square.isqrt() as i64
}

/// Degrees in the unit of angles: 1/256 of 1/4096 of a turn.
pub fn degrees(degrees: i64) -> i64 {
    degrees * 4096 * 256 / 360
}

/// The angle of a direction, in 1/4096 of a turn, clockwise from the top. Off
/// by less than a degree.
pub fn angle(x: i64, y: i64) -> i32 {
    let (across, up) = (x.abs(), (-y).abs());
    let most = across.max(up);
    if most == 0 {
        return 0;
    }
    // In one eighth of the circle: atan(t) is nearly t/8 + 0.273 t (1 - t) of
    // half a turn.
    let t = across.min(up) * ONE / most;
    let eighth = (t * 512 + t * (ONE - t) / ONE * 178) / ONE;
    let mut angle = if across <= up { eighth } else { 1024 - eighth };
    if y > 0 {
        angle = 2048 - angle;
    }
    if x < 0 {
        angle = 4096 - angle;
    }
    (angle % 4096) as i32
}

/// The direction of an angle, with a length of about `ONE`.
pub fn direction(angle: i64) -> (i64, i64) {
    // The reach of a circle is the same all around, so this is its own small
    // sine: Bhaskara's approximation.
    let sine = |angle: i64| {
        let angle = angle.rem_euclid(4096);
        let half = angle % 2048;
        let product = half * (2048 - half);
        let value = 16 * product * ONE / (5 * 2048 * 2048 - 4 * product);
        if angle < 2048 { value } else { -value }
    };
    (sine(angle), -sine(angle + 1024))
}

/// Numbers that look like chance, and are the same every time.
#[derive(Clone, Copy)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// From `least` to `most`, both included.
    pub fn between(&mut self, least: i64, most: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        least + (self.0 % (most - least).max(0).unsigned_abs().saturating_add(1)) as i64
    }
}
