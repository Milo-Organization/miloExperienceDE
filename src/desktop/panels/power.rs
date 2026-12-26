//! The power menu: turn off, sleep, restart, lock, sign out, or close the desktop,
//! and when the screen locks by itself.

use crate::panels::choices::LOCK_AFTER;
use crate::panels::controls::{self, Feel, Touches};
use crate::panels::panel::{Around, Order, Panel};
use alloc::format;
use uno::drawing::{Area, Canvas, Corners};
use uno::icons::Icon;
use uno::keys;
use uno::screen::KeyEvent;
use uno::shapes::Shape;
use uno::text::Style;

const WIDTH: i32 = 456;
const HEIGHT: i32 = 396;
const PADDING: i32 = 24;
/// The round buttons, and with the pills below them.
const BUTTONS: usize = 6;
const COUNT: usize = BUTTONS + LOCK_AFTER.len();
const PILL: i32 = 40;
const COLUMNS: usize = 3;
const COLUMN: i32 = (WIDTH - 2 * PADDING) / COLUMNS as i32;
const ROW: i32 = 124;
const RADIUS: i32 = 36;

#[derive(Default)]
pub struct Power {
    touches: Touches,
    /// The one that Enter takes. Turning off comes first.
    chosen: usize,
    /// Keys chose it, so that it needs a sign.
    is_typing: bool,
}

impl Power {
    pub fn new() -> Self {
        Self::default()
    }

    fn column(area: Area, which: usize) -> Area {
        if let Some(place) = which.checked_sub(BUTTONS) {
            // Four of them, with a small gap.
            let width = (WIDTH - 2 * PADDING - 3 * 3) / LOCK_AFTER.len() as i32;
            let x = area.x + PADDING + place as i32 * (width + 3);
            return Area::new(x, area.bottom() - PADDING - PILL, width, PILL);
        }
        Area::new(
            area.x + PADDING + (which % COLUMNS) as i32 * COLUMN,
            area.y + PADDING + Style::TITLE.line_height() + 16 + (which / COLUMNS) as i32 * ROW,
            COLUMN,
            2 * RADIUS + 10 + Style::LABEL.line_height(),
        )
    }

    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        let area = self.area(around);
        (0..COUNT).find(|&which| {
            let inside = if which < BUTTONS { 2 } else { 0 };
            Self::column(area, which).inside(inside).contains(x, y)
        })
    }

    fn act(which: usize, around: &Around) -> Option<Order> {
        match which {
            0 => Some(Order::TurnOff),
            1 => Some(Order::Sleep),
            2 => Some(Order::Restart),
            3 => Some(Order::Lock),
            4 => Some(Order::SignOut),
            5 => Some(Order::Leave),
            _ => {
                let mut choices = around.choices.clone();
                choices.lock_after = *LOCK_AFTER.get(which - BUTTONS)?;
                Some(Order::Choose(choices))
            }
        }
    }
}

/// The pill for a number of minutes. The first and the last one are round outside.
fn draw_pill(canvas: &mut Canvas, around: &Around, area: Area, place: usize, feel: Feel) {
    let scheme = around.scheme;
    let inner = controls::part_way(6, 20, feel.on).clamp(4, 20);
    let left = if place == 0 { 20 } else { inner };
    let is_last = place + 1 == LOCK_AFTER.len();
    let right = if is_last { 20 } else { inner };
    let corners = Corners {
        top_left: left,
        bottom_left: left,
        top_right: right,
        bottom_right: right,
    };
    let shown = controls::squeeze(area, feel, 2);
    let fill = controls::between(scheme.container_highest, scheme.primary, feel.on);
    let ink = controls::between(scheme.on_surface, scheme.on_primary, feel.on);
    canvas.round(shown, corners, fill, 236);
    controls::light(canvas, shown, corners, ink, feel);
    let name = match LOCK_AFTER[place] {
        0 => "Never".into(),
        minutes => format!("{minutes} min"),
    };
    canvas.write_in(area, Style::LABEL, &name, ink);
}

impl Panel for Power {
    fn area(&self, around: &Around) -> Area {
        Area::new(
            (around.screen.0 - WIDTH) / 2,
            (around.screen.1 - HEIGHT) / 2,
            WIDTH,
            HEIGHT,
        )
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let scheme = around.scheme;
        let area = self.area(around);
        let title = Area::new(
            area.x + PADDING,
            area.y + PADDING - 2,
            WIDTH - 2 * PADDING,
            Style::TITLE.line_height(),
        );
        canvas.write_in(title, Style::TITLE, "Power", scheme.on_surface);
        for (which, (icon, name)) in [
            (Icon::POWER, "Turn off"),
            (Icon::DARK_MODE_FILL, "Sleep"),
            (Icon::RESTART_ALT, "Restart"),
            (Icon::LOCK, "Lock"),
            (Icon::LOG_OUT, "Sign out"),
            (Icon::CLOSE, "Close desktop"),
        ]
        .into_iter()
        .enumerate()
        {
            let column = Self::column(area, which);
            let feel = self.touches.feel(which, self.chosen == which);
            let center = (column.x + column.width / 2, column.y + RADIUS);
            let radius = RADIUS - (feel.press * 4 / 256);
            let fill = controls::between(scheme.container_highest, scheme.primary, feel.on);
            let ink = controls::between(scheme.on_surface, scheme.on_primary, feel.on);
            canvas.shape_between(
                center,
                radius,
                Shape::Circle,
                Shape::Cookie(9),
                feel.on.clamp(0, 256),
                feel.on * 114 / 256,
                fill,
                256,
            );
            // A lighter middle under the pointer.
            let light = (feel.over * 20 + feel.press.max(0) * 24) / 256;
            canvas.circle(center.0, center.1, radius - 6, ink, light.max(0) as u32);
            let spot = Area::new(center.0 - 16, center.1 - 16, 32, 32);
            canvas.icon(spot, 30, icon, ink);
            let label = Area::new(
                column.x,
                column.y + 2 * RADIUS + 10,
                column.width,
                Style::LABEL.line_height(),
            );
            canvas.write_in(label, Style::LABEL, name, scheme.on_surface);
        }
        let first = Self::column(area, BUTTONS);
        let height = Style::LABEL.line_height();
        let label = Area::new(first.x, first.y - height - 8, WIDTH - 2 * PADDING, height);
        let words = "Lock by itself, if you have a password";
        canvas.write_left(label, Style::LABEL, words, scheme.on_surface_quiet);
        for (place, minutes) in LOCK_AFTER.into_iter().enumerate() {
            let which = BUTTONS + place;
            let is_on = minutes == around.choices.lock_after;
            let spot = Self::column(area, which);
            draw_pill(canvas, around, spot, place, self.touches.feel(which, is_on));
            if self.is_typing && self.chosen == which {
                controls::focus_ring(canvas, spot, 20, scheme);
            }
        }
    }

    fn step(&mut self, milliseconds: u32, around: &Around) -> bool {
        let chosen = self.chosen;
        let after = around.choices.lock_after;
        self.touches.step(milliseconds, COUNT, |which| {
            match which.checked_sub(BUTTONS) {
                None => which == chosen,
                Some(place) => LOCK_AFTER[place] == after,
            }
        })
    }

    fn point(&mut self, x: i32, y: i32, _is_down: bool, around: &Around) -> (bool, Option<Order>) {
        let over = self.at(x, y, around);
        let is_new = self.touches.point(over);
        self.is_typing &= !is_new;
        if let Some(over) = over
            && is_new
            && over < BUTTONS
        {
            self.chosen = over;
        }
        (is_new, None)
    }

    fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        self.touches.click(at);
        None
    }

    fn release(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        let which = self.touches.release(at)?;
        Self::act(which, around)
    }

    fn press(&mut self, key: KeyEvent, around: &Around) -> Option<Order> {
        if !key.is_pressed {
            return None;
        }
        self.touches.over = None;
        self.is_typing = true;
        let back = (self.chosen + COUNT - 1) % COUNT;
        let forth = (self.chosen + 1) % COUNT;
        match key.code {
            keys::LEFT => self.chosen = back,
            keys::RIGHT => self.chosen = forth,
            // Two rows of buttons, and one of pills.
            keys::UP if self.chosen >= BUTTONS => {
                self.chosen = (self.chosen - COLUMNS).min(BUTTONS - 1)
            }
            keys::UP => self.chosen = self.chosen.saturating_sub(COLUMNS),
            keys::DOWN if self.chosen < BUTTONS => self.chosen += COLUMNS,
            keys::TAB if key.held & KeyEvent::SHIFT != 0 => self.chosen = back,
            keys::TAB => self.chosen = forth,
            keys::ENTER => {
                self.touches.tap(self.chosen);
                return Self::act(self.chosen, around);
            }
            _ => {}
        }
        None
    }
}
