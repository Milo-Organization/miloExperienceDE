//! How the calculator looks.

use super::Calculator;
use super::keys::{KEYS, Key, SMALL};
use super::symbols;
use alloc::format;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{Font, Style};
use uno::widgets::Ui;

const SIDE: i32 = 14;
const GAP: i32 = 8;
const SMALL_HEIGHT: i32 = 36;
/// How high the part with the numbers is at least.
const DISPLAY: i32 = 150;
/// The sizes that a sum can have. The first one that fits is taken.
const SIZES: [i32; 5] = [52, 42, 32, 25, 19];

const fn number(size: i32) -> Style {
    Style::new(Font::Regular, size)
}

impl Calculator {
    /// Where the keys begin, and how high a big one is.
    fn keys(&self) -> (i32, i32) {
        let room = self.size.height - DISPLAY - SMALL_HEIGHT - SIDE - 5 * GAP;
        let width = (self.size.width - 2 * SIDE - 3 * GAP) / 4;
        let height = (room / 5).clamp(24, width.max(24));
        let top = self.size.height - SIDE - 5 * height - 4 * GAP - GAP - SMALL_HEIGHT;
        (top, height)
    }

    fn key_area(&self, place: usize) -> Area {
        let (top, height) = self.keys();
        let width = (self.size.width - 2 * SIDE - 3 * GAP) / 4;
        let x = SIDE + (place % 4) as i32 * (width + GAP);
        if place < SMALL {
            return Area::new(x, top, width, SMALL_HEIGHT);
        }
        let row = (place / 4 - 1) as i32;
        let y = top + SMALL_HEIGHT + GAP + row * (height + GAP);
        Area::new(x, y, width, height)
    }

    pub fn key_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..KEYS.len()).find(|&place| self.key_area(place).contains(x, y))
    }

    pub fn draw_all(&self, canvas: &mut Canvas, ui: &Ui) {
        canvas.fill(self.size, ui.scheme.surface);
        self.draw_sum(canvas, ui);
        for (place, &key) in KEYS.iter().enumerate() {
            self.draw_key(canvas, ui, place, key);
        }
    }

    fn draw_sum(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        let (bottom, _) = self.keys();
        let right = self.size.width - SIDE - 8;
        let room = right - SIDE - 8;
        let clip = canvas.clip;
        let left = Area::new(SIDE, 0, self.size.width - 2 * SIDE, bottom);
        canvas.clip = clip.overlap(&left);

        // The end is what someone is typing, so that has to be in sight.
        let mut write = |y: i32, style: Style, text: &str, color| {
            let width = symbols::width(style, text);
            symbols::write(canvas, right - width, y, style, text, color);
        };
        let live = self.live().map(|text| symbols::grouped(&text));
        let below = number(24);
        let mut y = bottom - 14 - below.line_height();
        match (self.problem, &live) {
            (Some(problem), _) => write(y + 4, Style::HEADING, problem, scheme.error),
            (None, Some(text)) => write(y, below, text, scheme.on_surface_quiet),
            (None, None) => {}
        }

        let text = if self.text.is_empty() {
            "0"
        } else {
            &self.text
        };
        let text = symbols::grouped(text);
        let fits = |size: &i32| symbols::width(number(*size), &text) <= room;
        let size = SIZES.into_iter().find(fits).unwrap_or(SIZES[4]);
        let style = number(size);
        // All sizes stand on the same line.
        y -= 6 + number(SIZES[0]).line_height();
        let down = number(SIZES[0]).ascent() - style.ascent();
        let color = if self.is_done {
            scheme.primary
        } else {
            scheme.on_surface
        };
        write(y + down, style, &text, color);

        let small = number(15);
        for (sum, result) in self.past.iter().rev() {
            y -= small.line_height() + 4;
            if y < 6 {
                break;
            }
            let line = format!("{} = {}", symbols::grouped(sum), symbols::grouped(result));
            write(y, small, &line, scheme.on_surface_quiet);
        }
        canvas.clip = clip;
    }

    fn draw_key(&self, canvas: &mut Canvas, ui: &Ui, place: usize, key: Key) {
        let scheme = &ui.scheme;
        let area = self.key_area(place);
        let (color, on) = match key {
            Key::Result => (scheme.primary, scheme.on_primary),
            Key::Clear => (scheme.tertiary_container, scheme.on_tertiary_container),
            Key::Text('0'..='9' | '.') | Key::Back => (scheme.container_high, scheme.on_surface),
            _ if place < SMALL => (scheme.container_low, scheme.on_surface_quiet),
            _ => (scheme.secondary_container, scheme.on_secondary_container),
        };
        // From round to a square with soft corners, on the way down.
        let part = self.pressed[place].value().clamp(0, 300);
        let round = area.height.min(area.width) / 2;
        let square = round * 2 / 5;
        let radius = round - (round - square) * part / 256;
        let color = ui.touched(color, on, self.hover.touch(place));
        canvas.round(area.inside(part * 2 / 256), radius.max(4), color, 256);
        let style = number(if place < SMALL {
            17
        } else {
            (area.height * 2 / 5).clamp(14, 28)
        });
        let mut bytes = [0; 4];
        let text = match key {
            Key::Text('²') => "x²",
            Key::Text('^') => return draw_power(canvas, area, style, on),
            Key::Text(character) => character.encode_utf8(&mut bytes),
            Key::Brackets => "( )",
            Key::Clear => "C",
            Key::Result => "=",
            Key::Back => {
                let size = (style.size).max(20);
                return canvas.icon(area, size, Icon::BACKSPACE, on);
            }
        };
        let width = symbols::width(style, text);
        let x = area.x + (area.width - width) / 2;
        let y = area.y + (area.height - style.line_height()) / 2;
        symbols::write(canvas, x, y, style, text, on);
    }
}

/// An x with a small y above it, which the font has no character for.
fn draw_power(canvas: &mut Canvas, area: Area, style: Style, color: u32) {
    let small = number(style.size * 2 / 3);
    let width = symbols::width(style, "x") + symbols::width(small, "y");
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height - style.line_height()) / 2;
    let end = canvas.write(x, y, style, "x", color);
    canvas.write(end, y, small, "y", color);
}
