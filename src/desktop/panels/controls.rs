//! What the panels on glass share: how things answer to the pointer and the
//! keyboard, and a few things to draw.
//!
//! Every thing that can be used has a number. `Touches` remembers which one is
//! under the pointer, held or chosen with the keys, and moves a few springs for
//! each, which the drawing then reads.

use crate::bars::{taskbar, topbar};
use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas, Corners, mix};
use uno::icons::Icon;
use uno::motion::Spring;
use uno::outline::{self, Step};
use uno::shapes::Shape;
use uno::text::Style;

/// The gap between a panel and the edges of the screen and the bars.
pub const EDGE: i32 = 8;

/// Where panels below the top bar begin.
pub fn below_bar() -> i32 {
    topbar::HEIGHT + EDGE
}

/// Where panels above the taskbar end, on a screen of this height.
pub fn above_taskbar(screen_height: i32) -> i32 {
    // The taskbar floats over the edge of the screen.
    screen_height - taskbar::GAP - taskbar::HEIGHT - EDGE
}

/// A spring from 0 to this is all the way.
const FULL: i32 = 4096;

/// How one thing is right now, all from 0 to 256.
#[derive(Clone, Copy, Default)]
pub struct Feel {
    /// The pointer is over it.
    pub over: i32,
    /// It is held down. Letting go bounces, so this can go a bit below zero.
    pub press: i32,
    /// It is on or chosen.
    pub on: i32,
}

#[derive(Clone, Copy)]
struct Springs {
    over: Spring,
    press: Spring,
    on: Spring,
    /// A key press holds it down for this much longer.
    tapped: u32,
    /// Before the first step, what is on is on at once.
    is_new: bool,
    is_on: bool,
}

const RESTING: Springs = Springs {
    over: Spring::new(0, 100, 1200),
    press: Spring::new(0, 45, 600),
    on: Spring::new(0, 75, 420),
    tapped: 0,
    is_new: true,
    is_on: false,
};

/// The state of all things in a panel that can be used.
#[derive(Default)]
pub struct Touches {
    springs: Vec<Springs>,
    /// Under the pointer.
    pub over: Option<usize>,
    /// The button went down on it, and is not up again.
    pub held: Option<usize>,
    /// Chosen with the keys, which draws a ring around it.
    pub focus: Option<usize>,
}

impl Touches {
    fn grow(&mut self, count: usize) {
        if self.springs.len() < count {
            self.springs.resize(count, RESTING);
        }
    }

    /// The pointer is over this one now. Returns whether that is new.
    pub fn point(&mut self, over: Option<usize>) -> bool {
        let is_new = self.over != over;
        self.over = over;
        if is_new && over.is_some() {
            self.focus = None;
        }
        is_new
    }

    /// The button went down on this one.
    pub fn click(&mut self, at: Option<usize>) {
        self.over = at;
        self.held = at;
        self.focus = None;
    }

    /// The button went up. Returns the one to act on: it was pressed there and
    /// the pointer is still on it.
    pub fn release(&mut self, at: Option<usize>) -> Option<usize> {
        let held = self.held.take();
        held.filter(|&held| at == Some(held))
    }

    /// Squeezes one for a moment, for a key.
    pub fn tap(&mut self, at: usize) {
        self.grow(at + 1);
        self.springs[at].tapped = 90;
    }

    /// Moves the focus by some places among `count`, around the ends.
    pub fn walk(&mut self, by: i32, count: usize) {
        if count == 0 {
            return;
        }
        let count = count as i32;
        let next = match self.focus {
            Some(focus) => (focus as i32 + by).rem_euclid(count),
            None if by < 0 => count - 1,
            None => 0,
        };
        self.focus = Some(next as usize);
    }

    /// Moves everything. `is_on` says which ones are on. Returns whether
    /// something still moves.
    pub fn step(&mut self, milliseconds: u32, count: usize, is_on: impl Fn(usize) -> bool) -> bool {
        self.grow(count);
        let mut moving = false;
        for (i, springs) in self.springs.iter_mut().enumerate() {
            let lit = self.over == Some(i) || self.focus == Some(i);
            let down = (self.held == Some(i) && self.over == Some(i)) || springs.tapped > 0;
            springs.tapped = springs.tapped.saturating_sub(milliseconds);
            springs.over.go_to(if lit { FULL } else { 0 });
            springs.press.go_to(if down { FULL } else { 0 });
            let on = if is_on(i) { FULL } else { 0 };
            if springs.is_new {
                springs.on.jump_to(on);
                springs.is_new = false;
            }
            springs.on.go_to(on);
            springs.is_on = on != 0;
            moving |= springs.over.step(milliseconds);
            moving |= springs.press.step(milliseconds);
            moving |= springs.on.step(milliseconds);
            moving |= springs.tapped > 0;
        }
        moving
    }

    /// `is_on` is for the first picture, before anything has moved.
    pub fn feel(&self, at: usize, is_on: bool) -> Feel {
        let part = |spring: &Spring| spring.value() / (FULL / 256);
        match self.springs.get(at) {
            Some(springs) => Feel {
                over: part(&springs.over),
                press: part(&springs.press),
                on: part(&springs.on),
            },
            None => Feel {
                over: if self.over == Some(at) || self.focus == Some(at) {
                    256
                } else {
                    0
                },
                press: 0,
                on: if is_on { 256 } else { 0 },
            },
        }
    }
}

/// A color between two, where `part` can leave 0..=256.
pub fn between(one: u32, two: u32, part: i32) -> u32 {
    mix(one, two, part.clamp(0, 256) as u32)
}

/// From one number to another, `part` of 256 of the way. It may overshoot.
pub fn part_way(from: i32, to: i32, part: i32) -> i32 {
    from + (to - from) * part / 256
}

/// Makes an area smaller by up to `pixels` on every side while it is pressed.
pub fn squeeze(area: Area, feel: Feel, pixels: i32) -> Area {
    area.inside((feel.press * pixels + 128) >> 8)
}

/// The light that lies on a thing under the pointer, and a stronger one while
/// it is pressed. `color` is the one of what is on the thing.
pub fn light(canvas: &mut Canvas, area: Area, corners: impl Into<Corners>, color: u32, feel: Feel) {
    let alpha = feel.over.clamp(0, 256) * 22 / 256 + feel.press.clamp(0, 256) * 22 / 256;
    canvas.round(area, corners, color, alpha as u32);
}

/// Shows which thing the keys are on.
pub fn focus_ring(canvas: &mut Canvas, area: Area, radius: i32, scheme: &Scheme) {
    let radius = radius.min(area.height.min(area.width) / 2) + 3;
    canvas.round_line(area.inside(-3), radius, 2, scheme.primary, 256);
}

/// Colors of a button: what it is filled with and what is on it, at rest and on.
#[derive(Clone, Copy)]
pub struct Paint {
    pub fill: u32,
    pub ink: u32,
    pub fill_on: u32,
    pub ink_on: u32,
}

impl Paint {
    /// For a round button that is a tone on the glass.
    pub fn tonal(scheme: &Scheme) -> Self {
        Self {
            fill: scheme.container_highest,
            ink: scheme.on_surface,
            fill_on: scheme.primary,
            ink_on: scheme.on_primary,
        }
    }
}

/// A round button with an icon, which becomes a rounded square when it is on.
pub fn round_button(
    canvas: &mut Canvas,
    area: Area,
    icons: (Icon, Icon),
    paint: Paint,
    feel: Feel,
    has_focus: bool,
    scheme: &Scheme,
) {
    let shown = squeeze(area, feel, 2);
    let size = shown.height.min(shown.width);
    let radius = part_way(size / 2, size * 3 / 10, feel.on).max(0);
    let fill = between(paint.fill, paint.fill_on, feel.on);
    let ink = between(paint.ink, paint.ink_on, feel.on);
    canvas.round(shown, radius, fill, 256);
    light(canvas, shown, radius, ink, feel);
    let icon = if feel.on > 128 { icons.1 } else { icons.0 };
    canvas.icon(shown, area.height * 9 / 16, icon, ink);
    if has_focus {
        focus_ring(canvas, area, radius, scheme);
    }
}

/// A button with a word in a pill.
pub fn pill_button(
    canvas: &mut Canvas,
    area: Area,
    text: &str,
    colors: (u32, u32),
    feel: Feel,
    has_focus: bool,
    scheme: &Scheme,
) {
    let shown = squeeze(area, feel, 2);
    canvas.round(shown, shown.height / 2, colors.0, 256);
    light(canvas, shown, shown.height / 2, colors.1, feel);
    canvas.write_in(shown.inside(2), Style::LABEL, text, colors.1);
    if has_focus {
        focus_ring(canvas, area, area.height / 2, scheme);
    }
}

/// The big scalloped shape with words below, for when there is nothing to show.
pub fn empty(
    canvas: &mut Canvas,
    area: Area,
    scheme: &Scheme,
    icon: Icon,
    title: &str,
    text: &str,
) {
    let height = 88 + 12 + Style::TITLE.line_height() + Style::BODY.line_height();
    let top = area.y + (area.height - height).max(0) / 2;
    let center = (area.x + area.width / 2, top + 44);
    let color = scheme.secondary_container;
    canvas.shape(center, 44, Shape::Cookie(10), 100, color, 256);
    let icon_area = Area::new(center.0 - 20, center.1 - 20, 40, 40);
    canvas.icon(icon_area, 36, icon, scheme.on_secondary_container);
    let title_area = Area::new(area.x, top + 100, area.width, Style::TITLE.line_height());
    canvas.write_in(title_area, Style::TITLE, title, scheme.on_surface);
    let text_area = Area::new(
        area.x,
        title_area.bottom(),
        area.width,
        Style::BODY.line_height(),
    );
    canvas.write_in(text_area, Style::BODY, text, scheme.on_surface_quiet);
}

/// The sine of an angle in 1/4096 of a turn, in 1/4096. Good to two parts in a
/// thousand, which is less than a pixel for anything that is drawn with it.
fn sine(angle: i32) -> i32 {
    let angle = angle.rem_euclid(4096);
    let half = i64::from(angle % 2048);
    // Bhaskara's curve, for one half of a turn.
    let product = half * (2048 - half);
    let value = (16 * 4096 * product / (5 * 2048 * 2048 - 4 * product)) as i32;
    if angle < 2048 { value } else { -value }
}

/// A part of a ring, clockwise from the top, with round ends. `part` of 1000 is
/// how much of the circle it covers.
pub fn ring(
    canvas: &mut Canvas,
    center: (i32, i32),
    radius: i32,
    thickness: i32,
    part: i32,
    color: u32,
    alpha: u32,
) {
    const PIECES: i32 = 72;
    let part = part.clamp(0, 1000);
    if part == 0 || radius <= 0 || thickness <= 0 || radius > 4096 {
        return;
    }
    let sweep = part * 4096 / 1000;
    let pieces = (part * PIECES / 1000).max(2);
    // In 1/64 pixels.
    let outer = radius * 64;
    let inner = (radius - thickness).max(0) * 64;
    let (center_x, center_y) = (center.0 * 64, center.1 * 64);
    let at = move |length: i32, angle: i32| {
        (
            center_x + length * sine(angle) / 4096,
            center_y - length * sine(angle + 1024) / 4096,
        )
    };
    let along = (0..=pieces).map(move |i| at(outer, sweep * i / pieces));
    let back = (0..=pieces)
        .rev()
        .map(move |i| at(inner, sweep * i / pieces));
    let start = at(outer, 0);
    let steps = core::iter::once(Step::Move(start.0, start.1))
        .chain(along.chain(back).map(|(x, y)| Step::Line(x, y)));
    outline::fill(canvas, steps, color, alpha);
    if part < 1000 {
        for angle in [0, sweep] {
            let middle = at((outer + inner) / 2, angle);
            let end = Shape::Circle;
            let spot = ((middle.0 + 32) / 64, (middle.1 + 32) / 64);
            canvas.shape(spot, thickness / 2, end, 0, color, alpha);
        }
    }
}
