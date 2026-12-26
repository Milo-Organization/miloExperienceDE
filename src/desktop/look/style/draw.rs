//! How the pictures, the color dots and the pills of "Wallpaper and style"
//! look.

use super::{
    DARK, DOT, FIRST_DOT, INSIDE, LIGHT, OUTSIDE, PREVIEW, Style, THUMB_HEIGHT, THUMB_RADIUS,
    THUMB_WIDTH, is_on,
};
use crate::look::wallpaper::Wallpaper;
use crate::panels::choices::SEEDS;
use crate::panels::controls;
use crate::panels::panel::Around;
use uno::drawing::{Area, Canvas, Corners};
use uno::icons::Icon;
use uno::shapes::Shape;
use uno::status_icons::BatteryPill;
use uno::text::{self, Style as Letters};

/// White or black, whichever can be read on a color.
fn ink_on(color: u32) -> u32 {
    let [_, red, green, blue] = color.to_be_bytes().map(u32::from);
    if red * 2 + green * 5 + blue > 140 * 8 {
        0x0010_1010
    } else {
        0x00FF_FFFF
    }
}

/// The corners of one of two pills that belong together. The chosen one is
/// round all around, the other one only outside.
fn pair_corners(is_first: bool, on: i32) -> Corners {
    let inner = controls::part_way(6, 20, on).clamp(4, 20);
    let (left, right) = if is_first { (20, inner) } else { (inner, 20) };
    Corners {
        top_left: left,
        bottom_left: left,
        top_right: right,
        bottom_right: right,
    }
}

impl Style {
    pub(super) fn draw_thumb(
        &self,
        canvas: &mut Canvas,
        around: &Around,
        area: Area,
        which: usize,
    ) {
        let scheme = around.scheme;
        let spot = Self::spot(area, which);
        let is_chosen = is_on(which, around.choices);
        let feel = self.touches.feel(which, is_chosen);
        // The chosen one steps back to make room for its ring.
        let inset = (feel.on * 5 + feel.press.max(0) * 3 + 128) / 256;
        let inset = inset.clamp(0, 12);
        let shown = spot.inside(inset);
        let radius = THUMB_RADIUS - inset / 2;
        let whole = (THUMB_WIDTH * THUMB_HEIGHT) as usize;
        match self.kept.thumbs.get(which).and_then(Option::as_ref) {
            Some(picture) if picture.pixels.len() >= whole => {
                let skip = (inset * THUMB_WIDTH + inset) as usize;
                let from = &picture.pixels[skip..];
                canvas.copy_round(shown, radius, from, THUMB_WIDTH as usize, 256);
            }
            _ => {
                canvas.round(shown, radius, scheme.container_highest, 256);
                canvas.icon(shown, 28, Icon::IMAGE, scheme.on_surface_quiet);
            }
        }
        controls::light(canvas, shown, radius, 0x00FF_FFFF, feel);
        if feel.on > 8 {
            let alpha = feel.on.clamp(0, 256) as u32;
            canvas.round_line(spot, THUMB_RADIUS + 3, 3, scheme.primary, alpha);
            let center = (spot.right() - 16, spot.y + 16);
            let size = 14 * feel.on.clamp(0, 320) / 256;
            canvas.shape(center, size, Shape::Cookie(9), 0, scheme.primary, 256);
            let check = Area::new(center.0 - 9, center.1 - 9, 18, 18);
            canvas.icon_faded(check, 18, Icon::CHECK, scheme.on_primary, alpha);
        }
        if self.touches.focus == Some(which) {
            controls::focus_ring(canvas, spot, THUMB_RADIUS + 3, scheme);
        }
        let name = Area::new(
            spot.x,
            spot.bottom() + 6,
            spot.width,
            Letters::SMALL.line_height(),
        );
        let color = if is_chosen {
            scheme.on_surface
        } else {
            scheme.on_surface_quiet
        };
        canvas.write_in(name, Letters::SMALL, Wallpaper::ALL[which].name(), color);
    }

    pub(super) fn draw_dot(&self, canvas: &mut Canvas, around: &Around, area: Area, which: usize) {
        let scheme = around.scheme;
        let spot = Self::spot(area, which);
        let is_chosen = is_on(which, around.choices);
        let feel = self.touches.feel(which, is_chosen);
        let color = match SEEDS.get((which - FIRST_DOT).wrapping_sub(1)) {
            Some(&seed) => seed,
            None => self
                .kept
                .from_wallpaper
                .map_or(scheme.primary_container, |(_, seed)| seed),
        };
        let center = (spot.x + DOT / 2, spot.y + DOT / 2);
        let grown = feel.over.clamp(0, 256) * 2 / 256 + feel.on * 2 / 256;
        let radius = DOT / 2 - 2 + grown - feel.press * 3 / 256;
        canvas.shape_between(
            center,
            radius,
            Shape::Circle,
            Shape::Cookie(9),
            feel.on.clamp(0, 256),
            // 40 degrees.
            feel.on * 455 / 256,
            color,
            256,
        );
        let ink = ink_on(color);
        if which == FIRST_DOT {
            let icon = if is_chosen {
                Icon::CHECK
            } else {
                Icon::WALLPAPER
            };
            canvas.icon(spot, 20, icon, ink);
        } else if feel.on > 8 {
            let alpha = feel.on.clamp(0, 256) as u32;
            canvas.icon_faded(spot, 20, Icon::CHECK, ink, alpha);
        }
        if self.touches.focus == Some(which) {
            controls::focus_ring(canvas, spot, DOT, scheme);
        }
    }

    pub(super) fn draw_pill(&self, canvas: &mut Canvas, around: &Around, area: Area, which: usize) {
        let scheme = around.scheme;
        let spot = Self::spot(area, which);
        let feel = self.touches.feel(which, is_on(which, around.choices));
        let corners = pair_corners(which == DARK || which == INSIDE, feel.on);
        let shown = controls::squeeze(spot, feel, 2);
        let fill = controls::between(scheme.container_highest, scheme.primary, feel.on);
        let ink = controls::between(scheme.on_surface, scheme.on_primary, feel.on);
        canvas.round(shown, corners, fill, 236);
        controls::light(canvas, shown, corners, ink, feel);
        let name = match which {
            DARK => "Dark",
            LIGHT => "Light",
            INSIDE => "Inside",
            _ => "Outside",
        };
        let words = text::width(Letters::LABEL, name);
        // What stands before the name.
        let battery = (which == INSIDE || which == OUTSIDE).then_some(BatteryPill {
            percent: PREVIEW,
            is_charging: false,
            shows_number: which == INSIDE,
        });
        let number = if which == OUTSIDE { "72%" } else { "" };
        let number_width = text::width(Letters::SMALL, number);
        let before = match battery {
            Some(battery) => {
                let gap = if number.is_empty() { 0 } else { 3 };
                battery.size(14).0 + gap + number_width
            }
            None => 20,
        };
        let mut x = spot.x + (spot.width - before - 8 - words) / 2;
        match battery {
            Some(battery) => {
                canvas.battery_pill(x, spot.y + 13, 14, &battery, ink, 256);
                if !number.is_empty() {
                    let after = x + battery.size(14).0 + 3;
                    let at = Area::new(after, spot.y, number_width + 2, spot.height);
                    canvas.write_left(at, Letters::SMALL, number, ink);
                }
            }
            None => {
                let icon = if which == DARK {
                    Icon::DARK_MODE
                } else {
                    Icon::LIGHT_MODE
                };
                canvas.icon(Area::new(x, spot.y + 10, 20, 20), 20, icon, ink);
            }
        }
        x += before + 8;
        let label = Area::new(x, spot.y, words + 2, spot.height);
        canvas.write_left(label, Letters::LABEL, name, ink);
        if self.touches.focus == Some(which) {
            controls::focus_ring(canvas, spot, 20, scheme);
        }
    }
}
