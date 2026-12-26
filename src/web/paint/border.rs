//! Lines around boxes.

use super::Clip;
use super::surface::Surface;
use crate::css::color::Color;
use crate::css::style::{LineStyle, Style};
use uno::drawing::{Area, Corners};
use uno::outline::{self, Step};

impl Surface<'_> {
    pub(super) fn border(
        &mut self,
        area: Area,
        round: Corners,
        widths: [i32; 4],
        style: &Style,
        alpha: u32,
    ) {
        if widths == [0; 4] {
            return;
        }
        let colors = [0, 1, 2, 3].map(|side| style.border[side].paint.color(style.text.color));
        let styles = [0, 1, 2, 3].map(|side| style.border[side].style);
        let is_same = widths.iter().all(|width| *width == widths[0])
            && colors.iter().all(|color| *color == colors[0])
            && styles.iter().all(|style| *style == styles[0]);
        let share = |color: Color| (color.alpha() * alpha) >> 8;
        if is_same && matches!(styles[0], LineStyle::Solid | LineStyle::Double) {
            let (width, color) = (widths[0], colors[0]);
            let mut canvas = self.canvas();
            if styles[0] == LineStyle::Double && width >= 3 {
                let line = width / 3;
                canvas.round_line(area, round, line, color.plain(), share(color));
                let inner = area.inside(width - line);
                canvas.round_line(inner, round, line, color.plain(), share(color));
            } else {
                canvas.round_line(area, round, width, color.plain(), share(color));
            }
            return;
        }
        let clip = Clip {
            area,
            corners: round,
        };
        self.within(clip, |surface| {
            for side in 0..4 {
                if widths[side] > 0 && share(colors[side]) > 0 {
                    surface.side(area, side, widths, colors, styles[side], alpha);
                }
            }
        });
    }

    fn side(
        &mut self,
        area: Area,
        side: usize,
        widths: [i32; 4],
        colors: [Color; 4],
        style: LineStyle,
        alpha: u32,
    ) {
        let [top, right, bottom, left] = widths;
        let color = colors[side];
        let share = (color.alpha() * alpha) >> 8;
        let (width, height) = (area.width, area.height);
        let line = match side {
            0 => Area::new(area.x, area.y, width, top),
            1 => Area::new(area.right() - right, area.y, right, height),
            2 => Area::new(area.x, area.bottom() - bottom, width, bottom),
            _ => Area::new(area.x, area.y, left, height),
        };
        if matches!(style, LineStyle::Dashed | LineStyle::Dotted) {
            let thick = widths[side];
            let long = if style == LineStyle::Dashed {
                3 * thick
            } else {
                thick
            };
            let whole = if side.is_multiple_of(2) {
                width
            } else {
                height
            };
            let mut place = 0;
            while place < whole {
                let dash = if side.is_multiple_of(2) {
                    Area::new(line.x + place, line.y, long, thick)
                } else {
                    Area::new(line.x, line.y + place, thick, long)
                };
                let round = if style == LineStyle::Dotted && thick > 2 {
                    thick / 2
                } else {
                    0
                };
                let dash = dash.overlap(&line);
                self.canvas().round(dash, round, color.plain(), share);
                place += 2 * long.max(1);
            }
            return;
        }
        let next = [(side + 1) % 4, (side + 3) % 4];
        let is_plain = next
            .iter()
            .all(|&other| widths[other] == 0 || colors[other] == color);
        if is_plain && share >= 256 {
            self.canvas().fill(line, color.plain());
            return;
        }
        // Where two sides meet, the line between them goes from corner to corner.
        let outer = [
            (area.x, area.y),
            (area.right(), area.y),
            (area.right(), area.bottom()),
            (area.x, area.bottom()),
        ];
        let inner = [
            (area.x + left, area.y + top),
            (area.right() - right, area.y + top),
            (area.right() - right, area.bottom() - bottom),
            (area.x + left, area.bottom() - bottom),
        ];
        let second = (side + 1) % 4;
        let points = [outer[side], outer[second], inner[second], inner[side]];
        let steps = points.iter().enumerate().map(|(place, &(x, y))| {
            let (x, y) = (x.clamp(-30_000, 30_000) * 64, y.clamp(-30_000, 30_000) * 64);
            if place == 0 {
                Step::Move(x, y)
            } else {
                Step::Line(x, y)
            }
        });
        outline::fill(&mut self.canvas(), steps, color.plain(), share);
    }
}
