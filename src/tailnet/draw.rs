//! How the window for Tailscale looks.

use super::{State, Tailnet, Target};
use alloc::format;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::qr_code::{BORDER, QrCode};
use uno::text::{self, Style};
use uno::widgets::{
    Button, Kind, Row, SWITCH_HEIGHT, SWITCH_WIDTH, Scroll, Ui, group_corners, wrapped,
};

const SIDE: i32 = 20;
const CARD: i32 = 84;
const TOP: i32 = 12 + CARD + 16;
const ROW: i32 = 60;
const FOOT: i32 = 60;

fn row_area(list: Area, row: usize) -> Area {
    let y = list.y + row as i32 * (ROW + 2);
    Area::new(list.x, y, list.width, ROW)
}

impl Tailnet {
    fn card(&self) -> Area {
        Area::new(SIDE, 12, self.size.width - 2 * SIDE, CARD)
    }

    fn switch_area(&self) -> Area {
        let card = self.card();
        Area::new(
            card.right() - 20 - SWITCH_WIDTH,
            card.y + (CARD - SWITCH_HEIGHT) / 2,
            SWITCH_WIDTH,
            SWITCH_HEIGHT,
        )
    }

    /// The part below the card.
    fn rest(&self) -> Area {
        let height = (self.size.height - TOP - FOOT).max(0);
        Area::new(SIDE, TOP, self.size.width - 2 * SIDE, height)
    }

    /// The part that the devices are in, and how many fit.
    pub fn list(&self) -> (Area, Scroll) {
        let area = self.rest();
        let total = self.model.devices.len();
        let shown = ((area.height + 2) / (ROW + 2)).max(1) as usize;
        let scroll = Scroll {
            total,
            shown,
            first: self.first.min(total.saturating_sub(shown)),
        };
        (area, scroll)
    }

    pub fn bar(&self) -> Area {
        let area = self.rest();
        Area::new(area.right() + 4, area.y, 12, area.height)
    }

    fn leave_button(&self) -> (Button<'static>, Area) {
        let button = Button::new("Leave network", Kind::Text);
        let width = button.width();
        let area = Area::new(
            self.size.width - SIDE - width,
            self.size.height - FOOT + 12,
            width,
            36,
        );
        (button, area)
    }

    /// Where the link stands, below the code.
    fn link_area(&self) -> Area {
        let rest = self.rest();
        Area::new(rest.x, rest.bottom() - 40, rest.width, 40)
    }

    pub fn target(&self, x: i32, y: i32) -> Option<Target> {
        // All of the card belongs to the switch.
        if self.card().contains(x, y) {
            return Some(Target::Switch);
        }
        match self.model.state {
            State::SignIn if self.link_area().contains(x, y) => Some(Target::Link),
            State::On => {
                if self.leave_button().1.contains(x, y) {
                    return Some(Target::Leave);
                }
                let (list, scroll) = self.list();
                if scroll.total > scroll.shown && self.bar().contains(x, y) {
                    return Some(Target::ScrollBar);
                }
                let count = scroll.shown.min(scroll.total - scroll.first);
                (0..count)
                    .find(|&row| row_area(list, row).contains(x, y))
                    .map(|row| Target::Device(scroll.first + row))
            }
            _ => None,
        }
    }

    pub fn draw_all(&self, canvas: &mut Canvas, ui: &Ui) {
        canvas.fill(self.size, ui.scheme.surface);
        self.draw_card(canvas, ui);
        let (icon, title, text) = match self.model.state {
            State::On => {
                self.draw_devices(canvas, ui);
                self.draw_foot(canvas, ui);
                return;
            }
            State::SignIn => {
                self.draw_link(canvas, ui);
                self.draw_foot(canvas, ui);
                return;
            }
            State::Connecting => (
                Icon::CLOUD,
                "Connecting",
                if self.model.problem.is_empty() {
                    "This takes a moment."
                } else {
                    &self.model.problem
                },
            ),
            State::Off => (
                Icon::SHARE,
                "Your devices, everywhere",
                "Turn it on to reach your other devices, as if all of them were in one place.",
            ),
        };
        ui.empty(canvas, self.rest(), icon, title, text);
        self.draw_foot(canvas, ui);
    }

    fn draw_card(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        let area = self.card();
        let touch = self.hover.touch(Target::Switch);
        let color = ui.touched(scheme.container, scheme.on_surface, touch);
        canvas.round(area, 24, color, 256);
        let is_on = self.model.state == State::On;
        let (badge, ink, icon) = if is_on {
            (scheme.primary, scheme.on_primary, Icon::SHARE_FILL)
        } else {
            let (badge, ink) = (scheme.secondary_container, scheme.on_secondary_container);
            (badge, ink, Icon::SHARE)
        };
        let middle = (area.x + 44, area.y + CARD / 2);
        canvas.circle(middle.0, middle.1, 24, badge, 256);
        let place = Area::new(middle.0 - 24, middle.1 - 24, 48, 48);
        canvas.icon(place, 24, icon, ink);
        let text = match self.model.state {
            State::On if self.model.network.is_empty() => "On".into(),
            State::On => format!("On, in {}", self.model.network),
            State::SignIn => "Waiting for you to sign in".into(),
            State::Connecting => "Connecting".into(),
            State::Off => "Off".into(),
        };
        let switch = self.switch_area();
        let (title, small) = (Style::TITLE, Style::BODY);
        let height = title.line_height() + small.line_height();
        let x = area.x + 84;
        let line = Area::new(
            x,
            area.y + (CARD - height) / 2,
            switch.x - x - 16,
            title.line_height(),
        );
        canvas.write_left(line, title, "Tailscale", scheme.on_surface);
        let below = Area::new(x, line.bottom(), line.width, small.line_height());
        canvas.write_left(below, small, &text, scheme.on_surface_quiet);
        ui.switch(canvas, switch, self.switch.value(), touch);
    }

    fn draw_devices(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        let (list, scroll) = self.list();
        let count = scroll.shown.min(scroll.total - scroll.first);
        let shown = self.model.devices.iter().enumerate();
        for (row, (place, device)) in shown.skip(scroll.first).take(count).enumerate() {
            let (badge, ink) = if device.is_online {
                (scheme.primary_container, scheme.on_primary_container)
            } else {
                (scheme.container_highest, scheme.on_surface_quiet)
            };
            let icon = if place == 0 { Icon::HOME } else { Icon::MEMORY };
            let row = Row {
                icon: Some((icon, badge, ink)),
                subtitle: &device.text,
                touch: self.hover.touch(Target::Device(place)),
                end: text::width(Style::BODY, &device.address) + 4,
                ..Row::new(&device.name)
            }
            .draw(canvas, ui, row_area(list, row), group_corners(row, count));
            canvas.write_left(row, Style::BODY, &device.address, scheme.on_surface_quiet);
        }
        let touch = self.hover.touch(Target::ScrollBar);
        scroll.draw(canvas, ui, self.bar(), touch);
    }

    /// The code for a phone, and the link for everyone else.
    fn draw_link(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        let rest = self.rest();
        let text = "Scan this with your phone, or open the link on any other device.";
        let mut y = rest.y;
        for line in wrapped(Style::BODY, text, rest.width) {
            let height = Style::BODY.line_height();
            let area = Area::new(rest.x, y, rest.width, height);
            canvas.write_in(area, Style::BODY, line, scheme.on_surface);
            y += height;
        }
        let link = self.link_area();
        let room = Area::new(rest.x, y + 12, rest.width, link.y - y - 20);
        if let Some(code) = &self.code {
            draw_code(canvas, room, code);
        }
        let touch = self.hover.touch(Target::Link);
        let color = ui.touched(scheme.container, scheme.on_surface, touch);
        canvas.round(link, 20, color, 256);
        canvas.icon(
            Area::new(link.x + 14, link.y, 20, 40),
            18,
            Icon::COPY,
            scheme.primary,
        );
        let place = Area::new(link.x + 40, link.y, link.width - 80, link.height);
        canvas.write_in(place, Style::BODY, &self.model.link, scheme.primary);
    }

    fn draw_foot(&self, canvas: &mut Canvas, ui: &Ui) {
        let (mut button, area) = self.leave_button();
        let is_on = self.model.state == State::On;
        if is_on {
            button.touch = self.hover.touch(Target::Leave);
            button.draw(canvas, ui, area);
        }
        let words = match &self.model.problem {
            _ if !self.message.is_empty() => &self.message,
            problem if !problem.is_empty() && self.model.state != State::Connecting => problem,
            _ if is_on => "Click a device to copy its address",
            _ => "",
        };
        let end = if is_on { area.x } else { area.right() };
        let place = Area::new(SIDE + 16, area.y, end - SIDE - 24, area.height);
        canvas.write_left(place, Style::BODY, words, ui.scheme.on_surface_quiet);
    }
}

/// Always dark on white, because cameras expect that.
fn draw_code(canvas: &mut Canvas, room: Area, code: &QrCode) {
    let count = (code.size() + 2 * BORDER) as i32;
    let square = (room.width.min(room.height) / count).max(1);
    let size = square * count;
    let left = room.x + (room.width - size) / 2;
    let top = room.y + (room.height - size) / 2;
    canvas.round(Area::new(left, top, size, size), 12, 0xFF_FFFF, 256);
    let start = BORDER as i32 * square;
    for y in 0..code.size() {
        for x in (0..code.size()).filter(|&x| code.is_dark(x, y)) {
            let x = left + start + x as i32 * square;
            let y = top + start + y as i32 * square;
            canvas.fill(Area::new(x, y, square, square), 0);
        }
    }
}
