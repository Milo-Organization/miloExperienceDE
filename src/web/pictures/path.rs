//! Reads the outlines in drawings, and turns them into straight pieces.

use crate::css::math::{ceil, cosine, root, sine};
use alloc::vec::Vec;

pub type Point = (f32, f32);
/// Points one after the other, and whether the last one goes back to the first.
pub type Ring = (Vec<Point>, bool);

/// The most points of one outline.
const MOST: usize = 20_000;

#[derive(Default)]
pub struct Path {
    pub rings: Vec<Ring>,
    here: Point,
    count: usize,
}

/// Reads numbers that may be right next to each other, as in "1.5.5-2".
pub struct Numbers<'a>(pub &'a str);

impl Numbers<'_> {
    fn skip_space(&mut self) {
        self.0 = self
            .0
            .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    }

    /// Zero or one, which need no space after them.
    fn flag(&mut self) -> Option<bool> {
        self.skip_space();
        let flag = self.0.chars().next()?;
        self.0 = &self.0[flag.len_utf8()..];
        match flag {
            '0' => Some(false),
            '1' => Some(true),
            _ => None,
        }
    }
}

impl Iterator for Numbers<'_> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        self.skip_space();
        let (number, rest) = crate::css::token::number(self.0)?;
        self.0 = rest;
        Some(number)
    }
}

impl Path {
    pub fn start(&mut self, to: Point) {
        self.rings.push((Vec::from([to]), false));
        self.here = to;
    }

    pub fn line(&mut self, to: Point) {
        if self.count >= MOST {
            return;
        }
        self.count += 1;
        match self.rings.last_mut() {
            Some((ring, false)) => ring.push(to),
            _ => self.rings.push((Vec::from([self.here, to]), false)),
        }
        self.here = to;
    }

    fn close(&mut self) {
        if let Some((ring, is_closed)) = self.rings.last_mut() {
            *is_closed = true;
            self.here = ring[0];
        }
    }

    fn curve(&mut self, one: Point, two: Point, end: Point) {
        const STEPS: i32 = 12;
        let from = self.here;
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let s = 1.0 - t;
            let at = |from: f32, one: f32, two: f32, end: f32| {
                s * s * s * from + 3.0 * s * s * t * one + 3.0 * s * t * t * two + t * t * t * end
            };
            self.line((
                at(from.0, one.0, two.0, end.0),
                at(from.1, one.1, two.1, end.1),
            ));
        }
    }

    fn bend(&mut self, middle: Point, end: Point) {
        let from = self.here;
        let near = |from: f32, middle: f32| from + (middle - from) * 2.0 / 3.0;
        self.curve(
            (near(from.0, middle.0), near(from.1, middle.1)),
            (near(end.0, middle.0), near(end.1, middle.1)),
            end,
        );
    }

    /// A part of an ellipse, as drawings write it.
    fn arc(&mut self, radius: Point, turn: f32, is_long: bool, is_right: bool, end: Point) {
        let from = self.here;
        let (mut rx, mut ry) = (radius.0.abs(), radius.1.abs());
        if rx == 0.0 || ry == 0.0 || from == end {
            self.line(end);
            return;
        }
        let (cos, sin) = (cosine(turn), sine(turn));
        let half = ((from.0 - end.0) / 2.0, (from.1 - end.1) / 2.0);
        let x = cos * half.0 + sin * half.1;
        let y = cos * half.1 - sin * half.0;
        let size = x * x / (rx * rx) + y * y / (ry * ry);
        if size > 1.0 {
            rx *= root(size);
            ry *= root(size);
        }
        let below = rx * rx * y * y + ry * ry * x * x;
        let mut factor = root(((rx * rx * ry * ry - below) / below).max(0.0));
        if is_long == is_right {
            factor = -factor;
        }
        let middle = (factor * rx * y / ry, -factor * ry * x / rx);
        let center = (
            cos * middle.0 - sin * middle.1 + (from.0 + end.0) / 2.0,
            sin * middle.0 + cos * middle.1 + (from.1 + end.1) / 2.0,
        );
        let angle = |x: f32, y: f32| crate::css::math::angle(y, x);
        let first = angle((x - middle.0) / rx, (y - middle.1) / ry);
        let last = angle((-x - middle.0) / rx, (-y - middle.1) / ry);
        let mut sweep = last - first;
        while is_right && sweep < 0.0 {
            sweep += 360.0;
        }
        while !is_right && sweep > 0.0 {
            sweep -= 360.0;
        }
        let steps = ceil(sweep.abs() / 9.0).clamp(1, 60);
        for step in 1..steps {
            let angle = first + sweep * step as f32 / steps as f32;
            let (x, y) = (rx * cosine(angle), ry * sine(angle));
            self.line((center.0 + cos * x - sin * y, center.1 + sin * x + cos * y));
        }
        self.line(end);
    }

    pub fn ellipse(&mut self, middle: Point, radius: Point) {
        for step in 0..48 {
            let angle = step as f32 * 7.5;
            let point = (
                middle.0 + radius.0 * cosine(angle),
                middle.1 + radius.1 * sine(angle),
            );
            if step == 0 {
                self.start(point);
            } else {
                self.line(point);
            }
        }
        self.close();
    }

    pub fn area(&mut self, corner: Point, size: Point, round: Point) {
        let (x, y) = corner;
        let (right, bottom) = (x + size.0, y + size.1);
        let (rx, ry) = (round.0.min(size.0 / 2.0), round.1.min(size.1 / 2.0));
        self.start((x + rx, y));
        self.line((right - rx, y));
        self.arc((rx, ry), 0.0, false, true, (right, y + ry));
        self.line((right, bottom - ry));
        self.arc((rx, ry), 0.0, false, true, (right - rx, bottom));
        self.line((x + rx, bottom));
        self.arc((rx, ry), 0.0, false, true, (x, bottom - ry));
        self.line((x, y + ry));
        self.arc((rx, ry), 0.0, false, true, (x + rx, y));
        self.close();
    }

    pub fn points(&mut self, text: &str, is_closed: bool) {
        let mut numbers = Numbers(text);
        let mut is_first = true;
        while let (Some(x), Some(y)) = (numbers.next(), numbers.next()) {
            if core::mem::take(&mut is_first) {
                self.start((x, y));
            } else {
                self.line((x, y));
            }
        }
        if is_closed {
            self.close();
        }
    }

    /// Reads what is in the "d" of a path. It ends where something is wrong.
    pub fn read(&mut self, text: &str) -> Option<()> {
        let mut numbers = Numbers(text);
        let mut command = ' ';
        // The control point before, for curves that go on smoothly.
        let mut before: Option<(char, Point)> = None;
        loop {
            numbers.skip_space();
            let next = numbers.0.chars().next()?;
            if next.is_ascii_alphabetic() {
                command = next;
                numbers.0 = &numbers.0[1..];
            } else if matches!(command, 'z' | 'Z' | ' ') {
                return None;
            }
            let from = if command.is_ascii_lowercase() {
                self.here
            } else {
                (0.0, 0.0)
            };
            let kind = command.to_ascii_lowercase();
            let point =
                |numbers: &mut Numbers| Some((from.0 + numbers.next()?, from.1 + numbers.next()?));
            let here = self.here;
            let mirrored = |kinds: [char; 2]| match before {
                Some((kind, control)) if kinds.contains(&kind) => {
                    (2.0 * here.0 - control.0, 2.0 * here.1 - control.1)
                }
                _ => here,
            };
            let mut control = None;
            match kind {
                'm' => {
                    let to = point(&mut numbers)?;
                    self.start(to);
                    // More points after the first one are lines.
                    command = if command == 'm' { 'l' } else { 'L' };
                }
                'l' => {
                    let to = point(&mut numbers)?;
                    self.line(to);
                }
                'h' => {
                    let x = from.0 + numbers.next()?;
                    self.line((x, here.1));
                }
                'v' => {
                    let y = from.1 + numbers.next()?;
                    self.line((here.0, y));
                }
                'c' => {
                    let one = point(&mut numbers)?;
                    let two = point(&mut numbers)?;
                    let end = point(&mut numbers)?;
                    self.curve(one, two, end);
                    control = Some(two);
                }
                's' => {
                    let one = mirrored(['c', 's']);
                    let two = point(&mut numbers)?;
                    let end = point(&mut numbers)?;
                    self.curve(one, two, end);
                    control = Some(two);
                }
                'q' => {
                    let middle = point(&mut numbers)?;
                    let end = point(&mut numbers)?;
                    self.bend(middle, end);
                    control = Some(middle);
                }
                't' => {
                    let middle = mirrored(['q', 't']);
                    let end = point(&mut numbers)?;
                    self.bend(middle, end);
                    control = Some(middle);
                }
                'a' => {
                    let radius = (numbers.next()?, numbers.next()?);
                    let turn = numbers.next()?;
                    let (is_long, is_right) = (numbers.flag()?, numbers.flag()?);
                    let end = point(&mut numbers)?;
                    self.arc(radius, turn, is_long, is_right, end);
                }
                'z' => self.close(),
                _ => return None,
            }
            before = control.map(|control| (kind, control));
        }
    }
}
