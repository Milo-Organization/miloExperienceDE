//! Text on pages, and what is in front of the entries of lists.

use super::surface::Surface;
use crate::css::color::Color;
use crate::css::style::{Image, Mark, Style};
use crate::flow::boxes::{Bullet, TextItem};
use core::ops::Range;
use uno::drawing::Area;
use uno::text::Ruler;

impl Surface<'_> {
    pub(super) fn text(
        &mut self,
        area: Area,
        item: &TextItem,
        range: Range<usize>,
        (is_right_to_left, has_dots): (bool, bool),
        alpha: u32,
    ) {
        let style = &item.style.text;
        let color = color_of(&item.style);
        let font = style.font();
        let share = (color.alpha() * alpha) >> 8;
        let text = &item.text[range];
        let mut end = area.x;
        let mut write = |x: i32, text: &str| {
            let (mut canvas, way) = (self.canvas(), Some(is_right_to_left));
            canvas.write_toward(x, area.y, font, text, color.plain(), share, way)
        };
        if is_right_to_left {
            // Room between the letters would break those that join.
            let start = if has_dots {
                write(area.x, "…")
            } else {
                area.x
            };
            write(start, text);
        } else if style.spacing == 0.0 {
            end = write(area.x, text);
        } else {
            let mut ruler = Ruler::new(font);
            for (place, (at, letter)) in text.char_indices().enumerate() {
                let more = (style.spacing * place as f32) as i32;
                let x = area.x + ruler.width() + more;
                let letter = &text[at..at + letter.len_utf8()];
                end = write(x, letter);
                ruler.add(letter);
            }
        }
        if has_dots && !is_right_to_left {
            write(end, "…");
        }
        let lines = &style.lines;
        let thick = (font.size / 14).max(1);
        let paint = lines.paint.unwrap_or(color);
        let base = area.y + font.ascent();
        let mut line = |y: i32| self.color(Area::new(area.x, y, area.width, thick), paint, alpha);
        if lines.under {
            line(base + thick + 1);
        }
        if lines.over {
            line(area.y);
        }
        if lines.through {
            line(base - font.size * 3 / 10);
        }
    }

    pub(super) fn bullet(&mut self, area: Area, style: &Style, bullet: &Bullet, alpha: u32) {
        let font = style.text.font();
        let color = style.text.color;
        let share = (color.alpha() * alpha) >> 8;
        let mut canvas = self.canvas();
        match bullet {
            Bullet::Text(text) => {
                canvas.write_faded(area.x, area.y, font, text, color.plain(), share);
            }
            Bullet::Shape(mark) => {
                let size = (font.size * 3 / 8).max(4);
                let y = area.y + font.ascent() - font.size * 3 / 10 - size / 2;
                let place = Area::new(area.x, y, size, size);
                match mark {
                    Mark::Circle => {
                        canvas.round_line(place, size / 2, 1, color.plain(), share);
                    }
                    Mark::Square => canvas.round(place, 0, color.plain(), share),
                    _ => canvas.round(place, size, color.plain(), share),
                }
            }
        }
    }
}

/// The color of text, also if it comes from what is behind it.
fn color_of(style: &Style) -> Color {
    let color = style.text.color;
    if !style.is_back_in_text || !color.is_nothing() {
        return color;
    }
    let mut images = style.backs.iter().filter_map(|back| back.image.as_ref());
    let stops = images.find_map(|image| match image {
        Image::Gradient(gradient) => Some(&gradient.stops),
        Image::Address(_) => None,
    });
    let own = style.back_color.color(color);
    stops.map_or(own, |stops| {
        stops
            .first()
            .zip(stops.last())
            .map_or(own, |(one, two)| one.0.mix(two.0, 0.5))
    })
}
