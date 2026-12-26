//! What is behind boxes: shadows, colors and pictures.

use super::gradient::Painter;
use super::surface::{Others, Surface, fit};
use super::{Clip, Item, corners, less};
use crate::css::style::{BackSize, Fit, Image, Shadow, Style};
use uno::drawing::{Area, Corners};

/// How much a color covers that has blurred things behind it, of 256.
const MILK: u32 = 244;

/// Makes corners as much rounder as the area gets larger.
fn grown(corners: Corners, by: i32) -> Corners {
    let more = |radius: i32| if radius > 0 { (radius + by).max(0) } else { 0 };
    Corners {
        top_left: more(corners.top_left),
        top_right: more(corners.top_right),
        bottom_right: more(corners.bottom_right),
        bottom_left: more(corners.bottom_left),
    }
}

impl Surface<'_> {
    pub(super) fn back(
        &mut self,
        item: &Item,
        area: Area,
        border: [i32; 4],
        ends: (bool, bool),
        others: &mut dyn Others,
    ) {
        let style = &*item.style;
        if let Some(mask) = &style.mask {
            self.stencil(area, style, mask, item.alpha, others);
            return;
        }
        let mut round = corners(style, area);
        if !ends.0 {
            (round.top_left, round.bottom_left) = (0, 0);
        }
        if !ends.1 {
            (round.top_right, round.bottom_right) = (0, 0);
        }
        for shadow in style
            .shadows
            .iter()
            .rev()
            .filter(|shadow| !shadow.is_inside)
        {
            self.shadow(area, round, shadow, style, item.alpha);
        }
        if !style.is_back_in_text {
            let color = style.back_color.color(style.text.color);
            let mut own = color.alpha();
            if style.blurs_behind && own > 0 {
                // Text would be sharp behind it, so not much of that is seen.
                own = own.max(MILK);
            }
            let alpha = (own * item.alpha) >> 8;
            self.canvas().round(area, round, color.plain(), alpha);
            if !style.backs.is_empty() {
                let clip = Clip {
                    area,
                    corners: round,
                };
                let inner = Area::new(
                    area.x + border[3],
                    area.y + border[0],
                    area.width - border[1] - border[3],
                    area.height - border[0] - border[2],
                );
                self.within(clip, |surface| {
                    surface.back_pictures(inner, style, item.alpha, others);
                });
            }
        }
        for shadow in style.shadows.iter().filter(|shadow| shadow.is_inside) {
            self.inner_shadow(area, round, border, shadow, style, item.alpha);
        }
        let mut border = border;
        if !ends.0 {
            border[3] = 0;
        }
        if !ends.1 {
            border[1] = 0;
        }
        self.border(area, round, border, style, item.alpha);
    }

    fn shadow(&mut self, area: Area, round: Corners, shadow: &Shadow, style: &Style, alpha: u32) {
        let color = shadow.paint.color(style.text.color);
        let alpha = (color.alpha() * alpha) >> 8;
        if alpha == 0 {
            return;
        }
        let is_ring = shadow.blur == 0 && shadow.x == 0 && shadow.y == 0;
        let spread = shadow.spread;
        let larger = area.inside(-spread);
        let round = grown(round, spread);
        if is_ring {
            if spread > 0 {
                self.canvas()
                    .round_line(larger, round, spread, color.plain(), alpha);
            }
        } else if shadow.blur == 0 {
            let place = larger.moved(shadow.x, shadow.y);
            if style.back_color.color(style.text.color).alpha() >= 256 {
                self.canvas().round(place, round, color.plain(), alpha);
                return;
            }
            // Nothing of it is seen through the box.
            let (top, bottom) = (area.y.max(place.y), area.bottom().min(place.bottom()));
            let height = (bottom - top).max(0);
            for part in [
                Area::new(place.x, place.y, place.width, area.y - place.y),
                Area::new(
                    place.x,
                    area.bottom(),
                    place.width,
                    place.bottom() - area.bottom(),
                ),
                Area::new(place.x, top, area.x - place.x, height),
                Area::new(area.right(), top, place.right() - area.right(), height),
            ] {
                let corners = Corners::default();
                let clip = Clip {
                    area: part,
                    corners,
                };
                self.within(clip, |surface| {
                    surface.canvas().round(place, round, color.plain(), alpha);
                });
            }
        } else {
            let place = larger.moved(shadow.x, 0);
            let radius = round.top_left;
            self.canvas()
                .shadow(place, radius, shadow.blur, shadow.y, color.plain(), alpha);
        }
    }

    /// Only lines at the edges, which is what most of them are.
    fn inner_shadow(
        &mut self,
        area: Area,
        round: Corners,
        border: [i32; 4],
        shadow: &Shadow,
        style: &Style,
        alpha: u32,
    ) {
        let color = shadow.paint.color(style.text.color);
        let alpha = (color.alpha() * alpha) >> 8;
        if shadow.blur > 2 || alpha == 0 {
            return;
        }
        let inner = Area::new(
            area.x + border[3],
            area.y + border[0],
            area.width - border[1] - border[3],
            area.height - border[0] - border[2],
        );
        let round = less(round, border);
        if shadow.spread > 0 {
            let width = shadow.spread;
            self.canvas()
                .round_line(inner, round, width, color.plain(), alpha);
        }
        let clip = Clip {
            area: inner,
            corners: round,
        };
        self.within(clip, |surface| {
            let Area {
                x,
                y,
                width,
                height,
            } = inner;
            let down = if shadow.y > 0 {
                y
            } else {
                inner.bottom() + shadow.y
            };
            let right = if shadow.x > 0 {
                x
            } else {
                inner.right() + shadow.x
            };
            let mut canvas = surface.canvas();
            canvas.shade(
                Area::new(x, down, width, shadow.y.abs()),
                color.plain(),
                alpha,
            );
            canvas.shade(
                Area::new(right, y, shadow.x.abs(), height),
                color.plain(),
                alpha,
            );
        });
    }

    /// Draws all pictures behind a box. The first one is on top.
    pub(super) fn back_pictures(
        &mut self,
        area: Area,
        style: &Style,
        alpha: u32,
        others: &mut dyn Others,
    ) {
        for back in style.backs.iter().rev() {
            let Some(image) = &back.image else { continue };
            let room = (area.width, area.height);
            let address = match image {
                Image::Address(address) => Some(others.address(address)),
                Image::Gradient(_) => None,
            };
            let natural = match &address {
                Some(address) => match others.pictures().size(address) {
                    Some(size) => Some(size),
                    None => continue,
                },
                None => None,
            };
            let (width, height) = match (&back.size, natural) {
                (BackSize::Cover, Some(natural)) => fit(Fit::Cover, natural, room),
                (BackSize::Contain, Some(natural)) => fit(Fit::Contain, natural, room),
                (BackSize::Natural, Some(natural)) => natural,
                (BackSize::Exact(width, height), natural) => {
                    let (width, height) = (width.get(Some(room.0)), height.get(Some(room.1)));
                    match (width, height, natural) {
                        (Some(width), Some(height), _) => (width, height),
                        (Some(width), None, Some((w, h))) => (width, width * h / w.max(1)),
                        (None, Some(height), Some((w, h))) => (height * w / h.max(1), height),
                        (None, None, Some(natural)) => natural,
                        (width, height, None) => {
                            (width.unwrap_or(room.0), height.unwrap_or(room.1))
                        }
                    }
                }
                (_, None) => room,
            };
            if width <= 0 || height <= 0 {
                continue;
            }
            let x = back.x.or_zero(room.0 - width);
            let y = back.y.or_zero(room.1 - height);
            // Everything where the picture is, maybe more than once.
            let place = Area::new(
                if back.repeats.0 { area.x } else { area.x + x },
                if back.repeats.1 { area.y } else { area.y + y },
                if back.repeats.0 { area.width } else { width },
                if back.repeats.1 { area.height } else { height },
            );
            let (from_x, from_y) = (
                if back.repeats.0 { x } else { 0 },
                if back.repeats.1 { y } else { 0 },
            );
            match (image, address) {
                (Image::Gradient(gradient), _) => {
                    let painter = Painter::new(gradient, (width, height));
                    self.colors(place.overlap(&area), alpha, |x, y, line| {
                        let y = (y - from_y).rem_euclid(height);
                        painter.row((x - from_x).rem_euclid(width), y, width, line);
                    });
                }
                (_, Some(address)) => {
                    let Some(picture) = others.pictures().fitted(&address, width, height) else {
                        continue;
                    };
                    let stride = width as usize;
                    self.colors(place, alpha, |x, y, line| {
                        let y = (y - from_y).rem_euclid(height) as usize;
                        let row = &picture.pixels[y * stride..(y + 1) * stride];
                        let mut from = (x - from_x).rem_euclid(width) as usize;
                        for to in line {
                            *to = row[from];
                            from += 1;
                            if from == stride {
                                from = 0;
                            }
                        }
                    });
                }
                _ => {}
            }
        }
    }
}
