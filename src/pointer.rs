//! The pointer: a smooth arrow, and arrows for changing the size of windows.
//! Each is drawn once from an outline into a small picture with see-through.

use alloc::vec;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::outline::{self, Step};

/// The width and height of the pictures.
const SIDE: i32 = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Arrow,
    /// Left and right.
    Across,
    /// Up and down.
    Down,
    /// From the top left to the bottom right.
    Falling,
    /// From the bottom left to the top right.
    Rising,
}

struct Picture {
    /// The color, already mixed with its own see-through, and how much of what
    /// is below stays, 0..=256.
    pixels: Vec<(u32, u16)>,
    /// The pixel in the picture that the pointer points at.
    hot: (i32, i32),
}

pub struct Pointer {
    pictures: [Picture; 5],
}

/// The corners of the arrow, in 1/64 pixels from its tip.
const ARROW: [(i32, i32); 7] = [
    (0, 0),
    (0, 1100),
    (270, 850),
    (470, 1280),
    (660, 1190),
    (470, 760),
    (830, 760),
];

/// A double arrow that lies flat, around its middle.
const DOUBLE: [(i32, i32); 10] = [
    (-608, 0),
    (-224, -352),
    (-224, -112),
    (224, -112),
    (224, -352),
    (608, 0),
    (224, 352),
    (224, 112),
    (-224, 112),
    (-224, 352),
];

/// A polygon whose corners are a bit round: curves through each corner, starting
/// `radius` before it.
fn rounded(points: &[(i32, i32)], radius: i32, offset: (i32, i32)) -> Vec<Step> {
    let count = points.len();
    let toward = |from: (i32, i32), to: (i32, i32)| {
        let (x, y) = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
        let length = ((x * x + y * y) as u64).isqrt().max(1) as i64;
        let step = i64::from(radius).min(length / 2);
        (
            from.0 + (x * step / length) as i32,
            from.1 + (y * step / length) as i32,
        )
    };
    let mut steps = Vec::with_capacity(count * 2 + 1);
    for i in 0..count {
        let corner = points[i];
        let before = toward(corner, points[(i + count - 1) % count]);
        let after = toward(corner, points[(i + 1) % count]);
        let at = |p: (i32, i32)| (p.0 + offset.0, p.1 + offset.1);
        let (before, corner, after) = (at(before), at(corner), at(after));
        steps.push(if i == 0 {
            Step::Move(before.0, before.1)
        } else {
            Step::Line(before.0, before.1)
        });
        steps.push(Step::Curve(corner.0, corner.1, after.0, after.1));
    }
    let first = steps[0];
    if let Step::Move(x, y) = first {
        steps.push(Step::Line(x, y));
    }
    steps
}

/// The coverage of a shape, one value 0..=255 per pixel, grown by `grow` 1/64
/// pixels in every direction.
fn mask(points: &[(i32, i32)], origin: (i32, i32), grow: i32) -> Vec<u8> {
    let mut pixels = vec![0u32; (SIDE * SIDE) as usize];
    let mut canvas = Canvas::new(&mut pixels, SIDE as u32, SIDE as u32);
    // Drawing it around a circle of places gives the grown shape.
    const AROUND: [(i32, i32); 8] = [
        (256, 0),
        (181, 181),
        (0, 256),
        (-181, 181),
        (-256, 0),
        (-181, -181),
        (0, -256),
        (181, -181),
    ];
    let mut draw = |dx: i32, dy: i32| {
        let steps = rounded(points, 80, (origin.0 + dx, origin.1 + dy));
        outline::fill(&mut canvas, steps.iter().copied(), 0x00FF_FFFF, 256);
    };
    draw(0, 0);
    if grow > 0 {
        for (x, y) in AROUND {
            draw(x * grow / 256, y * grow / 256);
        }
    }
    pixels.iter().map(|&pixel| (pixel & 0xFF) as u8).collect()
}

/// A simple blur of 3x3 pixels.
fn soften(mask: &[u8]) -> Vec<u8> {
    let side = SIDE as usize;
    let at = |x: isize, y: isize| {
        let is_inside = (0..side as isize).contains(&x) && (0..side as isize).contains(&y);
        if is_inside {
            u32::from(mask[y as usize * side + x as usize])
        } else {
            0
        }
    };
    let mut soft = vec![0; side * side];
    for y in 0..side as isize {
        for x in 0..side as isize {
            let mut sum = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    sum += at(x + dx, y + dy);
                }
            }
            soft[y as usize * side + x as usize] = (sum / 9) as u8;
        }
    }
    soft
}

/// A dark shape with a white edge and a soft shadow.
fn picture(points: &[(i32, i32)], hot: (i32, i32)) -> Picture {
    let origin = (hot.0 * 64, hot.1 * 64);
    let body = mask(points, origin, 0);
    let edge = mask(points, origin, 100);
    let shadow = soften(&soften(&mask(points, (origin.0, origin.1 + 110), 100)));
    let pixels = (0..(SIDE * SIDE) as usize)
        .map(|i| {
            // From the back to the front, keeping the color mixed with its own
            // see-through.
            let mut color = [0u32; 3];
            let mut below = 256;
            let mut lay = |paint: [u32; 3], alpha: u32| {
                for (color, paint) in color.iter_mut().zip(paint) {
                    *color = (*color * (256 - alpha) + paint * alpha) >> 8;
                }
                below = (below * (256 - alpha)) >> 8;
            };
            let part = |value: u8| (u32::from(value) * 256 + 127) / 255;
            lay([0, 0, 0], (part(shadow[i]) * 90) >> 8);
            lay([255, 255, 255], part(edge[i]));
            lay([24, 24, 28], part(body[i]));
            let [red, green, blue] = color;
            (red << 16 | green << 8 | blue, below as u16)
        })
        .collect();
    Picture { pixels, hot }
}

impl Pointer {
    pub fn new() -> Self {
        let turned = |turn: fn((i32, i32)) -> (i32, i32)| {
            let points: Vec<_> = DOUBLE.iter().map(|&point| turn(point)).collect();
            picture(&points, (15, 15))
        };
        Self {
            pictures: [
                picture(&ARROW, (4, 3)),
                turned(|p| p),
                turned(|(x, y)| (y, x)),
                turned(|(x, y)| ((x - y) * 181 / 256, (x + y) * 181 / 256)),
                turned(|(x, y)| ((x + y) * 181 / 256, (y - x) * 181 / 256)),
            ],
        }
    }

    fn picture(&self, shape: Shape) -> &Picture {
        &self.pictures[shape as usize]
    }

    /// Where the pointer is drawn when it points at a place.
    pub fn area(&self, shape: Shape, x: i32, y: i32) -> Area {
        let hot = self.picture(shape).hot;
        Area::new(x - hot.0, y - hot.1, SIDE, SIDE)
    }

    pub fn draw(
        &self,
        pixels: &mut [u32],
        screen: (i32, i32),
        clip: Area,
        shape: Shape,
        at: (i32, i32),
    ) {
        let area = self.area(shape, at.0, at.1);
        let visible = area
            .overlap(&clip)
            .overlap(&Area::new(0, 0, screen.0, screen.1));
        let picture = &self.picture(shape).pixels;
        for y in visible.y..visible.bottom() {
            for x in visible.x..visible.right() {
                let (color, rest) = picture[((y - area.y) * SIDE + x - area.x) as usize];
                let rest = u32::from(rest);
                if rest >= 256 {
                    continue;
                }
                let pixel = &mut pixels[(y * screen.0 + x) as usize];
                let red_blue = (((*pixel & 0x00FF_00FF) * rest) >> 8) & 0x00FF_00FF;
                let green = (((*pixel & 0x0000_FF00) * rest) >> 8) & 0x0000_FF00;
                *pixel = (red_blue | green) + color;
            }
        }
    }
}
