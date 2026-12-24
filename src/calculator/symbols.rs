//! Text with a root sign and pi, which the fonts do not have. Digits before the
//! point are in groups of three.

use alloc::string::String;
use uno::drawing::Canvas;
use uno::outline::{self, Step};
use uno::text::{self, Style};

/// Root: a line of points, in thousandths of the size of the text, with the bottom of
/// the letters at zero.
const ROOT: [(i32, i32); 10] = [
    (40, 330),
    (150, 390),
    (285, 110),
    (450, 810),
    (640, 810),
    (640, 735),
    (512, 735),
    (330, -20),
    (255, -20),
    (118, 285),
];
const PI: [(i32, i32); 14] = [
    (40, 520),
    (600, 520),
    (600, 440),
    (510, 440),
    (510, 120),
    (560, 0),
    (470, 0),
    (425, 110),
    (425, 440),
    (225, 440),
    (225, 0),
    (140, 0),
    (140, 440),
    (40, 440),
];
/// How wide both are, with the space around them.
const WIDTH: i32 = 640;

fn symbol(character: char) -> Option<&'static [(i32, i32)]> {
    match character {
        '√' => Some(&ROOT),
        'π' => Some(&PI),
        _ => None,
    }
}

/// Puts a small space between every three digits before the point.
pub fn grouped(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let is_digit = |c: char| c.is_ascii_digit();
        let length = rest.find(|c| !is_digit(c)).unwrap_or(rest.len());
        if length == 0 {
            let (character, after) = rest.split_at(first.len_utf8());
            result.push_str(character);
            rest = after;
            // What comes after a point stays together.
            if first == '.' {
                let length = rest.find(|c| !is_digit(c)).unwrap_or(rest.len());
                result.push_str(&rest[..length]);
                rest = &rest[length..];
            }
            continue;
        }
        for (place, digit) in rest[..length].char_indices() {
            if place > 0 && (length - place).is_multiple_of(3) {
                result.push(' ');
            }
            result.push(digit);
        }
        rest = &rest[length..];
    }
    result
}

/// The parts of a text: what the font has, or one symbol.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    core::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = match symbol(first) {
            Some(_) => first.len_utf8(),
            None => rest.find(|c| symbol(c).is_some()).unwrap_or(rest.len()),
        };
        let (part, after) = rest.split_at(end);
        rest = after;
        Some(part)
    })
}

fn drawn(part: &str) -> Option<&'static [(i32, i32)]> {
    part.chars().next().and_then(symbol)
}

pub fn width(style: Style, text: &str) -> i32 {
    let width = |part| match drawn(part) {
        Some(_) => style.size * WIDTH / 1000,
        None => text::width(style, part),
    };
    parts(text).map(width).sum()
}

/// Writes from `x` on, with the top of the line at `y`.
pub fn write(canvas: &mut Canvas, mut x: i32, y: i32, style: Style, text: &str, color: u32) {
    let bottom = y + style.ascent();
    for part in parts(text) {
        let Some(points) = drawn(part) else {
            x = canvas.write(x, y, style, part, color);
            continue;
        };
        let at = |&(across, up): &(i32, i32)| {
            let far = |part: i32| part * style.size * 64 / 1000;
            (x * 64 + far(across), bottom * 64 - far(up))
        };
        let steps = points.iter().enumerate().map(|(place, point)| {
            let (x, y) = at(point);
            if place == 0 {
                Step::Move(x, y)
            } else {
                Step::Line(x, y)
            }
        });
        outline::fill(canvas, steps, color, 256);
        x += style.size * WIDTH / 1000;
    }
}
