//! Draws the door. The card in the middle is a pane of glass, and everything else is
//! right on the wallpaper.

use super::{CELL_WIDTH, Door, ENTER, PADDING, PEOPLE, PICTURE, Person, RESTART, SLEEP, TURN_OFF};
use crate::bars::status::{Network, Status};
use crate::panels::choices::BatteryNumber;
use crate::panels::controls::{self, Paint};
use crate::panels::month::{month_name, weekday_name};
use alloc::format;
use alloc::string::String;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::shapes::Shape;
use uno::status_icons::{BatteryPill, strength_of};
use uno::text::{self, Font, Style};
use uno::widgets::FIELD_HEIGHT;

const WHITE: u32 = 0x00FF_FFFF;
/// How much darker the wallpaper gets, so that white text is easy to read on it.
const DARKER: u32 = 90;
const CLOCK: Style = Style::new(Font::Bold, 92);
const SMALL_CLOCK: Style = Style::new(Font::Bold, 48);
/// Lower screens get the small clock, and no date.
const SMALL_SCREEN: i32 = 700;

/// What the door shows about the device.
pub struct View<'a> {
    pub screen: (i32, i32),
    pub scheme: &'a Scheme,
    pub status: &'a Status,
    pub number: BatteryNumber,
}

/// A round picture with the first letter of a name.
fn draw_picture(
    canvas: &mut Canvas,
    center: (i32, i32),
    radius: i32,
    person: &Person,
    scheme: &Scheme,
) {
    let (fill, ink) = scheme.accent(usize::from(person.number) + 3);
    canvas.shape(center, radius, Shape::Cookie(9), 0, fill, 256);
    let letter = person.name.chars().next().unwrap_or('?');
    let letter: String = letter.to_uppercase().collect();
    let style = Style::new(Font::Bold, radius * 9 / 10);
    let area = Area::new(
        center.0 - radius,
        center.1 - style.line_height() / 2,
        2 * radius,
        style.line_height(),
    );
    canvas.write_in(area, style, &letter, ink);
}

impl Door {
    /// What is behind the glass: the time, everyone, and the buttons.
    pub fn draw_behind(&self, canvas: &mut Canvas, view: &View) {
        let screen = Area::new(0, 0, view.screen.0, view.screen.1);
        canvas.dim(screen, 0, DARKER);
        self.draw_time(canvas, view);
        draw_status(canvas, view);
        let device = Area::new(24, screen.bottom() - 50, screen.width / 2, 32);
        canvas.write_left(device, Style::HEADING, &self.device, WHITE);
        for (place, person) in self.people.iter().enumerate() {
            if let Some(cell) = self.cell(view.screen, place) {
                self.draw_person(canvas, view, cell, place, person);
            }
        }
        for (which, icon) in [
            (SLEEP, Icon::DARK_MODE_FILL),
            (RESTART, Icon::RESTART_ALT),
            (TURN_OFF, Icon::POWER),
        ] {
            controls::round_button(
                canvas,
                Self::button(view.screen, which),
                (icon, icon),
                Paint::tonal(view.scheme),
                self.touches.feel(which, false),
                self.touches.focus == Some(which),
                view.scheme,
            );
        }
    }

    fn draw_time(&self, canvas: &mut Canvas, view: &View) {
        let Some(date) = view.status.date else {
            return;
        };
        let card = Self::card(view.screen);
        let is_small = view.screen.1 < SMALL_SCREEN;
        let style = if is_small { SMALL_CLOCK } else { CLOCK };
        let day = Style::TITLE.line_height();
        let height = style.line_height() + if is_small { 0 } else { day };
        let top = ((card.y - height) / 2).max(0);
        let line = Area::new(0, top, view.screen.0, style.line_height());
        let time = format!("{:02}:{:02}", date.hour, date.minute);
        canvas.write_in(line, style, &time, WHITE);
        if !is_small {
            let (weekday, month) = (weekday_name(date.weekday), month_name(date.month));
            let text = format!("{weekday}, {month} {}", date.day);
            let line = Area::new(0, line.bottom(), view.screen.0, day);
            canvas.write_in(line, Style::TITLE, &text, WHITE);
        }
    }

    fn draw_person(
        &self,
        canvas: &mut Canvas,
        view: &View,
        cell: Area,
        place: usize,
        person: &Person,
    ) {
        let feel = self.touches.feel(PEOPLE + place, place == self.chosen);
        let shown = controls::squeeze(cell.inside(3), feel, 3);
        let soft = (feel.on.clamp(0, 256) * 50 / 256) as u32;
        canvas.round(shown, 18, WHITE, soft);
        controls::light(canvas, shown, 18, WHITE, feel);
        let center = (cell.x + cell.width / 2, cell.y + 38);
        draw_picture(canvas, center, 26, person, view.scheme);
        let height = Style::LABEL.line_height();
        let name = Area::new(cell.x + 6, cell.y + 70, CELL_WIDTH - 12, height);
        canvas.write_in(name, Style::LABEL, &person.name, WHITE);
        if Some(person.number) == self.inside {
            let dot = (center.0 + 20, center.1 + 20);
            canvas.circle(dot.0, dot.1, 6, view.scheme.surface, 256);
            canvas.circle(dot.0, dot.1, 4, view.scheme.primary, 256);
        }
    }

    /// What is on the glass.
    pub fn draw_card(&self, canvas: &mut Canvas, view: &View) {
        let scheme = view.scheme;
        let card = Self::card(view.screen);
        let Some(person) = self.person() else {
            canvas.write_in(card, Style::BODY, "Nobody can sign in", scheme.on_surface);
            return;
        };
        let center = (card.x + card.width / 2, card.y + PADDING + PICTURE);
        draw_picture(canvas, center, PICTURE, person, scheme);
        let style = Style::TITLE_LARGE;
        let name = Area::new(
            card.x + PADDING,
            center.1 + PICTURE + 12,
            card.width - 2 * PADDING,
            style.line_height(),
        );
        canvas.write_in(name, style, &person.name, scheme.on_surface);

        let field = self.field_area(view.screen).moved(self.shake.value(), 0);
        let enter = self.enter_area(view.screen);
        let feel = self.touches.feel(ENTER, false);
        if person.has_password {
            let has_focus = self.touches.focus.is_none();
            self.field.draw_in(canvas, &self.ui, field, has_focus);
            if self.field.text().next().is_none() {
                let hint = Area::new(field.x + 20, field.y, field.width - 40, FIELD_HEIGHT);
                canvas.write_left(hint, Style::BODY, "Password", scheme.on_surface_quiet);
            }
            let paint = Paint {
                fill: scheme.primary,
                ink: scheme.on_primary,
                ..Paint::tonal(scheme)
            };
            let icon = Icon::ARROW_FORWARD;
            controls::round_button(canvas, enter, (icon, icon), paint, feel, false, scheme);
        } else {
            let colors = (scheme.primary, scheme.on_primary);
            let text = match self.inside {
                Some(inside) if inside == person.number => "Unlock",
                _ => "Sign in",
            };
            controls::pill_button(canvas, field, text, colors, feel, false, scheme);
        }

        let is_other = self.inside.is_some_and(|inside| inside != person.number);
        let (note, color) = match &self.problem {
            Some(problem) => (problem.as_str(), scheme.error),
            // Only one can be signed in at a time.
            None if is_other => (
                "This closes all programs of the one who is signed in",
                scheme.on_surface_quiet,
            ),
            None if self.inside.is_some() => ("Locked", scheme.on_surface_quiet),
            None => return,
        };
        let height = Style::SMALL.line_height();
        let line = Area::new(card.x + 12, field.bottom() + 14, card.width - 24, height);
        canvas.write_in(line, Style::SMALL, note, color);
    }
}

/// The battery and the network, in the top right corner.
fn draw_status(canvas: &mut Canvas, view: &View) {
    let status = view.status;
    let mut right = view.screen.0 - 24;
    if let Some(percent) = status.battery {
        let is_inside = view.number == BatteryNumber::Inside;
        let pill = BatteryPill {
            percent,
            is_charging: status.is_charging,
            shows_number: is_inside,
        };
        let (width, height) = pill.size(18);
        right -= width;
        canvas.battery_pill(right, 20, height, &pill, WHITE, 256);
        right -= 12;
        if !is_inside {
            let number = format!("{percent}%");
            let width = text::width(Style::LABEL, &number);
            right -= width;
            let area = Area::new(right, 20, width + 4, height);
            canvas.write_left(area, Style::LABEL, &number, WHITE);
            right -= 12;
        }
    }
    let icon = Area::new(right - 20, 19, 20, 20);
    match status.network {
        Network::Wifi(_) => {
            canvas.wifi_strength(icon, 20, strength_of(status.signal), WHITE, 256);
        }
        Network::Cable => canvas.icon(icon, 20, Icon::ETHERNET, WHITE),
        Network::None => {}
    }
    // A password looks the same with the wrong layout, so this says which one it is.
    if let Some(name) = &status.layout {
        let area = Area::new(icon.x - 42, 19, 30, 20);
        canvas.write_in(area, Style::LABEL, name, WHITE);
    }
}
