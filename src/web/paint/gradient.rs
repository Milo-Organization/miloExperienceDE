//! Colors that go from one to another.

use crate::css::color::{Color, NOTHING};
use crate::css::math::{angle, cosine, root, round, sine};
use crate::css::style::{Gradient, GradientShape, Reach};
use alloc::vec::Vec;
use core::f32::consts::SQRT_2;

/// How many colors a gradient has.
const COUNT: usize = 512;

/// Everything about a gradient in an area of some size.
pub struct Painter {
    colors: Vec<u32>,
    kind: Kind,
    repeats: bool,
    /// Where the first and the last color are.
    range: (f32, f32),
}

enum Kind {
    /// Where the first pixel is, and how far each one goes on.
    Line(f32, f32, f32),
    Circle((f32, f32), (f32, f32)),
    Turn((f32, f32), f32),
}

impl Painter {
    pub fn new(gradient: &Gradient, size: (i32, i32)) -> Self {
        let (width, height) = (size.0 as f32, size.1 as f32);
        let point = |place: &(crate::css::values::Length, crate::css::values::Length)| {
            (
                place.0.or_zero(size.0) as f32,
                place.1.or_zero(size.1) as f32,
            )
        };
        let line = |x: f32, y: f32| {
            let length = (width * x).abs() + (height * y).abs();
            let length = length.max(0.001);
            let first = 0.5 - (width * x + height * y) / 2.0 / length;
            (Kind::Line(first, x / length, y / length), length)
        };
        let (kind, length) = match &gradient.shape {
            GradientShape::Line(degrees) => line(sine(*degrees), -cosine(*degrees)),
            GradientShape::Corner(right, down) => {
                // The two other corners have the same color.
                let longest = root(width * width + height * height).max(0.001);
                let x = if *right { height } else { -height };
                let y = if *down { width } else { -width };
                line(x / longest, y / longest)
            }
            GradientShape::Circle {
                middle,
                is_round,
                reach,
            } => {
                let (x, y) = point(middle);
                let (near_x, far_x) = (x.min(width - x).abs(), x.max(width - x));
                let (near_y, far_y) = (y.min(height - y).abs(), y.max(height - y));
                let radius = match reach {
                    Reach::NearSide if *is_round => (near_x.min(near_y), near_x.min(near_y)),
                    Reach::FarSide if *is_round => (far_x.max(far_y), far_x.max(far_y)),
                    Reach::NearSide => (near_x, near_y),
                    Reach::FarSide => (far_x, far_y),
                    Reach::NearCorner if *is_round => {
                        let radius = root(near_x * near_x + near_y * near_y);
                        (radius, radius)
                    }
                    Reach::FarCorner if *is_round => {
                        let radius = root(far_x * far_x + far_y * far_y);
                        (radius, radius)
                    }
                    Reach::NearCorner => (near_x * SQRT_2, near_y * SQRT_2),
                    Reach::FarCorner => (far_x * SQRT_2, far_y * SQRT_2),
                    Reach::Exact(x, y) => {
                        let x = x.or_zero(size.0) as f32;
                        (x, y.get(Some(size.1)).map_or(x, |y| y as f32))
                    }
                };
                let radius = (radius.0.max(0.5), radius.1.max(0.5));
                (Kind::Circle((x, y), radius), radius.0)
            }
            GradientShape::Turn(middle, start) => (Kind::Turn(point(middle), *start), 360.0),
        };
        // Colors without a place are in the middle between those around them.
        let count = gradient.stops.len();
        let mut stops: Vec<(Color, Option<f32>)> = gradient
            .stops
            .iter()
            .map(|(color, place)| {
                let place = place.as_ref().and_then(|place| {
                    // As many small parts as possible, because this gives whole pixels.
                    let part = place.times(16.0).get(Some(round(length)))?;
                    Some(part as f32 / 16.0 / length)
                });
                (*color, place)
            })
            .collect();
        if let Some(first) = stops.first_mut() {
            first.1.get_or_insert(0.0);
        }
        if count > 1 {
            stops[count - 1].1.get_or_insert(1.0);
        }
        let mut places: Vec<f32> = Vec::with_capacity(count);
        for place in 0..count {
            let before = places.last().copied().unwrap_or(f32::MIN);
            let own = stops[place].1.unwrap_or_else(|| {
                let next = (place..count).find(|&next| stops[next].1.is_some());
                let next = next.unwrap_or(place);
                let steps = (next - place + 1) as f32;
                before + (stops[next].1.unwrap_or(1.0) - before) / steps
            });
            places.push(own.max(before));
        }
        let range = match (places.first(), places.last()) {
            (Some(&first), Some(&last)) if last > first => (first, last),
            (Some(&first), _) => (first, first + 0.0001),
            _ => (0.0, 1.0),
        };
        let colors = (0..COUNT).map(|step| {
            let at = range.0 + (range.1 - range.0) * step as f32 / (COUNT - 1) as f32;
            let next = places.iter().position(|&place| place > at);
            let color = match next {
                None => stops.last().map_or(NOTHING, |(color, _)| *color),
                Some(0) => stops[0].0,
                Some(next) => {
                    let (from, to) = (places[next - 1], places[next]);
                    let amount = (at - from) / (to - from).max(0.0001);
                    stops[next - 1].0.mix(stops[next].0, amount)
                }
            };
            color.0
        });
        Self {
            colors: colors.collect(),
            kind,
            repeats: gradient.repeats,
            range,
        }
    }

    fn color(&self, place: f32) -> u32 {
        let mut place = (place - self.range.0) / (self.range.1 - self.range.0);
        if self.repeats {
            place -= crate::css::math::floor(place) as f32;
        }
        self.colors[(place.clamp(0.0, 1.0) * (COUNT - 1) as f32) as usize]
    }

    /// Fills a row from a place on, and starts again at the left after `width`.
    pub fn row(&self, x: i32, y: i32, width: i32, line: &mut [u32]) {
        let down = y as f32 + 0.5;
        if let Kind::Line(first, across, along) = self.kind {
            let start = first + down * along;
            if across.abs() * width as f32 <= 0.0005 {
                line.fill(self.color(start));
                return;
            }
        }
        let mut place = x;
        for to in line {
            let right = place as f32 + 0.5;
            *to = self.color(match &self.kind {
                Kind::Line(first, across, along) => first + right * across + down * along,
                Kind::Circle(middle, radius) => {
                    let x = (right - middle.0) / radius.0;
                    let y = (down - middle.1) / radius.1;
                    root(x * x + y * y)
                }
                Kind::Turn(middle, start) => {
                    let degrees = angle(down - middle.1, right - middle.0) + 90.0 - start;
                    let turns = degrees / 360.0;
                    turns - crate::css::math::floor(turns) as f32
                }
            });
            place += 1;
            if place == width {
                place = 0;
            }
        }
    }
}
