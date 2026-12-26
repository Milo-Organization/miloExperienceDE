//! The shape of the edge of a pane, worked out once for a radius and a lens
//! width: how much the glass bends at each pixel, how much of the pixel it
//! covers, and how the light falls on it.
//!
//! Only the top left corner and the top edge are stored. The others are the
//! same, mirrored.

use alloc::vec::Vec;

/// What happens at one pixel of the edge.
#[derive(Clone, Copy, Default)]
pub struct Point {
    /// How far away the background that shows here is, towards the middle, in
    /// eighths of pixels.
    pub x: i16,
    pub y: i16,
    /// How much of the pixel is inside, 0..=256.
    pub cover: u16,
    /// How much of the light catches here, where 256 is all of it, at the top
    /// left and bottom right, and at the two other corners. Where on the side
    /// the pixel is makes it weaker still, see `paint`.
    pub light: u16,
    pub other_light: u16,
    /// How much darker a light pane gets, to show its edge where no light
    /// does.
    pub shade: u16,
    pub other_shade: u16,
    /// How much of the background shows without blur, 0..=32. The rim of thick
    /// glass is clearer than its middle.
    pub clear: u16,
}

/// The line of light, and how wide it is.
const LINE: i64 = 256;
const LINE_WIDTH: i64 = PIXEL * 5 / 4;
/// The faint glow inside of the line, which makes the glass look thick.
const GLOW: i64 = 14;
/// The soft dark edge of light panes.
const SHADE: i64 = 19;
/// How clear the very edge is, of 32.
const CLEAR: i64 = 32;
/// One pixel, in the numbers used here.
const PIXEL: i64 = 256;
/// The length of a direction.
const UNIT: i64 = 4096;

pub struct Map {
    /// The radius and lens width that it was made for.
    made: Option<(i32, i32)>,
    size: i32,
    corner: Vec<Point>,
    edge: Vec<Point>,
}

/// How strong something is that fades out over `length`, at a depth: 0..=256,
/// fast at first.
fn fading(depth: i64, length: i64) -> i64 {
    let left = (length - depth.max(0)).max(0) * PIXEL / length;
    left * left / PIXEL
}

/// One pixel that is `depth` inside of the edge, where (x, y) with a length of
/// `UNIT` points out of the pane, for a corner at the top left.
fn point(depth: i64, out_x: i64, out_y: i64, width: i64) -> Point {
    let cover = (depth + PIXEL / 2).clamp(0, PIXEL);
    let mut point = Point {
        cover: cover as u16,
        ..Point::default()
    };
    if cover == 0 {
        return point;
    }
    let depth = depth.max(0);
    if width > 0 && depth < width * PIXEL {
        // 2h (1 - sqrt(1 - x^2)) with x = 1 - depth / h
        let x = UNIT - depth * UNIT / (width * PIXEL);
        let rest = (UNIT * UNIT - x * x).unsigned_abs().isqrt() as i64;
        let moved = 16 * width * (UNIT - rest) / UNIT;
        point.x = (-out_x * moved / UNIT) as i16;
        point.y = (-out_y * moved / UNIT) as i16;
    }
    // The part of the pixel that the line covers.
    let line = (cover - (depth + PIXEL / 2 - LINE_WIDTH).clamp(0, PIXEL)).max(0) * PIXEL / cover;
    let glow = fading(depth, (width * PIXEL / 2).max(4 * PIXEL));
    // Darkest a little inside of the rim, so that the rim itself stays bright.
    let soft = fading((depth - 3 * PIXEL).abs(), 6 * PIXEL);
    if width > 0 {
        // Fully clear near the rim, then fading into the soft middle.
        point.clear = (fading(depth, width * PIXEL) * 2 * CLEAR / PIXEL).min(CLEAR) as u16;
    }
    // How much a side faces the light, 0..=UNIT. The light comes from the top
    // left, and leaves at the bottom right.
    let facing = |x: i64, y: i64| (x + y).abs() * 181 / 256;
    let lit = |facing: i64| ((line * LINE + glow * GLOW) * facing / (UNIT * PIXEL)) as u16;
    let dark =
        |facing: i64| (soft * SHADE * (UNIT - facing * 5 / 8).max(0) / (UNIT * PIXEL)) as u16;
    let (here, there) = (facing(out_x, out_y), facing(out_x, -out_y));
    (point.light, point.other_light) = (lit(here), lit(there));
    (point.shade, point.other_shade) = (dark(here), dark(there));
    point
}

impl Map {
    pub const fn new() -> Self {
        Self {
            made: None,
            size: 0,
            corner: Vec::new(),
            edge: Vec::new(),
        }
    }

    /// How many pixels from a corner or an edge something happens.
    pub fn size(&self) -> i32 {
        self.size
    }

    /// Returns whether there is a map now.
    pub fn make(&mut self, radius: i32, width: i32) -> bool {
        if self.made == Some((radius, width)) {
            return true;
        }
        self.made = None;
        self.size = radius.max(width).max(7);
        let size = self.size as usize;
        if !super::sized(&mut self.corner, size * size) || !super::sized(&mut self.edge, size) {
            return false;
        }
        let (radius, width) = (i64::from(radius), i64::from(width));
        let middle = |i: usize| i as i64 * PIXEL + PIXEL / 2;
        for (i, place) in self.edge.iter_mut().enumerate() {
            *place = point(middle(i), 0, -UNIT, width);
        }
        for (i, place) in self.corner.iter_mut().enumerate() {
            let (x, y) = (middle(i % size), middle(i / size));
            let (from_x, from_y) = (radius * PIXEL - x, radius * PIXEL - y);
            let (depth, out_x, out_y) = if from_x > 0 && from_y > 0 {
                let length = ((from_x * from_x + from_y * from_y) as u64).isqrt() as i64;
                let length = length.max(1);
                (
                    radius * PIXEL - length,
                    -from_x * UNIT / length,
                    -from_y * UNIT / length,
                )
            } else {
                // Two straight edges meet. Where the lens is wider than the
                // radius, one turns smoothly into the other.
                let near = |d: i64| {
                    let near = (width.max(1) * PIXEL - d).max(0) / 16 + 1;
                    near * near * near
                };
                let (a, b) = (near(x), near(y));
                let length = ((a as i128 * a as i128 + b as i128 * b as i128) as u128).isqrt();
                let toward = |part: i64| (i128::from(part) * i128::from(UNIT)) as u128 / length;
                (x.min(y), -(toward(a) as i64), -(toward(b) as i64))
            };
            *place = point(depth, out_x, out_y, width);
        }
        self.made = Some((radius as i32, width as i32));
        true
    }

    /// The pixel that is `x` from the left and `y` from the top of the corner.
    pub fn corner(&self, x: i32, y: i32) -> Point {
        self.corner[(y * self.size + x) as usize]
    }

    /// The pixel of a straight edge at a depth. Its bend is in `y`.
    pub fn edge(&self, depth: i32) -> Point {
        self.edge[depth as usize]
    }
}
