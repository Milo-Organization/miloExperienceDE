//! Quick settings: the battery, the sound and the things that are switched
//! often, in a small panel in the top right corner.

use crate::bars::status::{Network, Tailscale};
use crate::panels::apps;
use crate::panels::choices::BatteryNumber;
use crate::panels::controls::{self, Feel, Paint, Touches};
use crate::panels::panel::{Around, Kind, Order, Panel};
use alloc::format;
use alloc::string::String;
use uno::drawing::{Area, Canvas, Corners};
use uno::icons::Icon;
use uno::keys;
use uno::screen::KeyEvent;
use uno::status_icons::{BatteryPill, strength_of};
use uno::text::Style;

const WIDTH: i32 = 340;
const HEIGHT: i32 = 376;
const PADDING: i32 = 20;
const INNER: i32 = WIDTH - 2 * PADDING;
/// The sound slider, and how far its handle goes from end to end.
const TRACK_HEIGHT: i32 = 40;
const TRAVEL: i32 = INNER - 4;

const SLIDER: usize = 0;
const WIFI: usize = 1;
const CABLE: usize = 2;
const DARK: usize = 3;
const WALLPAPER: usize = 4;
const CALENDAR: usize = 5;
const TERMINAL: usize = 6;
const STYLE: usize = 7;
const SETTINGS: usize = 8;
const POWER: usize = 9;
const TAILSCALE: usize = 10;
const COUNT: usize = 11;
/// From the top left to the bottom right, for the keys.
const ORDER: [usize; COUNT] = [
    STYLE, SETTINGS, POWER, SLIDER, WIFI, CABLE, TAILSCALE, DARK, WALLPAPER, CALENDAR, TERMINAL,
];

#[derive(Default)]
pub struct Quick {
    touches: Touches,
    /// The volume while the pointer drags it, before the device says it back.
    dragged: Option<u8>,
}

impl Quick {
    pub fn new() -> Self {
        Self::default()
    }

    fn spot(area: Area, which: usize) -> Area {
        let (left, top) = (area.x + PADDING, area.y + PADDING);
        match which {
            SLIDER => Area::new(left, top + 52, INNER, TRACK_HEIGHT + 8),
            WIFI => Area::new(left, top + 112, (INNER - 8) / 2, 64),
            CABLE => Area::new(left + (INNER - 8) / 2 + 8, top + 112, (INNER - 8) / 2, 64),
            TAILSCALE => Area::new(left, top + 184, INNER, 64),
            DARK..=TERMINAL => {
                let column = (which - DARK) as i32;
                Area::new(left + column * (INNER / 4) + 11, top + 262, 52, 52)
            }
            _ => {
                let from_right = (POWER - which) as i32;
                Area::new(area.right() - PADDING - 36 - from_right * 42, top, 36, 36)
            }
        }
    }

    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        let area = self.area(around);
        (0..COUNT).find(|&which| {
            let mut spot = Self::spot(area, which);
            // The labels below the round ones belong to them.
            if (DARK..=TERMINAL).contains(&which) {
                spot.height += 21;
            }
            spot.contains(x, y) && (which != SLIDER || around.status.volume.is_some())
        })
    }

    fn is_on(which: usize, around: &Around) -> bool {
        match which {
            WIFI => matches!(around.status.network, Network::Wifi(_)),
            CABLE => around.status.network == Network::Cable,
            TAILSCALE => !matches!(around.status.tailscale, Tailscale::Unused | Tailscale::Off),
            DARK => around.choices.is_dark,
            TERMINAL => Self::terminal(around).is_some(),
            _ => false,
        }
    }

    /// The window of a terminal that is open.
    fn terminal(around: &Around) -> Option<u64> {
        around
            .windows
            .iter()
            .rev()
            .find(|(_, app)| *app == apps::TERMINAL)
            .map(|&(id, _)| id)
    }

    fn act(which: usize, around: &Around) -> Option<Order> {
        match which {
            WIFI | CABLE => Some(Order::Start("settings", "network")),
            TAILSCALE => Some(match around.status.tailscale {
                Tailscale::Off => Order::Tailscale(true),
                Tailscale::Connecting | Tailscale::On(_) => Order::Tailscale(false),
                // There is something to read first.
                Tailscale::Unused | Tailscale::SignIn => Order::Start("tailnet", ""),
            }),
            DARK => {
                let mut choices = around.choices.clone();
                choices.is_dark = !choices.is_dark;
                Some(Order::Choose(choices))
            }
            WALLPAPER | STYLE => Some(Order::Open(Kind::Style)),
            CALENDAR => Some(Order::Open(Kind::Month)),
            TERMINAL => Some(match Self::terminal(around) {
                Some(id) => Order::Raise(id),
                None => Order::Start("terminal", ""),
            }),
            SETTINGS => Some(Order::Start("settings", "")),
            POWER => Some(Order::Open(Kind::Power)),
            _ => None,
        }
    }

    fn volume(&self, around: &Around) -> Option<u8> {
        let known = around.status.volume?;
        Some(self.dragged.unwrap_or(known).min(100))
    }

    /// Follows the pointer on the slider. Gives an order when the volume changes.
    fn drag(&mut self, x: i32, around: &Around) -> Option<Order> {
        let before = self.volume(around)?;
        let track = Self::spot(self.area(around), SLIDER);
        let along = x.saturating_sub(track.x + 2).clamp(0, TRAVEL);
        let volume = ((along * 100 + TRAVEL / 2) / TRAVEL) as u8;
        self.dragged = Some(volume);
        (volume != before).then_some(Order::SetVolume(volume))
    }

    fn draw_battery(canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let status = around.status;
        let (left, top) = (area.x + PADDING, area.y + PADDING);
        let room = Self::spot(area, STYLE).x - left - 8;
        let Some(percent) = status.battery else {
            let line = Area::new(left, top, room, 36);
            canvas.write_left(line, Style::HEADING, "Plugged in", scheme.on_surface);
            return;
        };
        let percent = percent.min(100);
        let is_outside = around.choices.battery_number == BatteryNumber::Outside;
        let pill = BatteryPill {
            percent,
            is_charging: status.is_charging,
            shows_number: !is_outside,
        };
        let (width, height) = pill.size(18);
        let y = top + (36 - height) / 2;
        canvas.battery_pill(left, y, height, &pill, scheme.on_surface, 256);
        let detail = match (status.is_charging, percent) {
            (true, 100) => "Full",
            (true, _) => "Charging",
            (false, 0..=20) => "Low",
            (false, _) => "On battery",
        };
        let words = if is_outside {
            format!("{percent}%")
        } else {
            String::from(detail)
        };
        let x = left + width + 8;
        let room = room - width - 8;
        // The time, if the device knows it.
        let time = (status.minutes > 0).then(|| {
            let (hours, minutes) = (status.minutes / 60, status.minutes % 60);
            let until = if status.is_charging {
                "until full"
            } else {
                "left"
            };
            match hours {
                0 => format!("{minutes} min {until}"),
                _ => format!("{hours} h {minutes} min {until}"),
            }
        });
        let second = match (is_outside, time) {
            (true, Some(time)) => Some(format!("{detail}, {time}")),
            (true, None) => Some(String::from(detail)),
            (false, time) => time,
        };
        match second {
            Some(second) => {
                let lines = Style::HEADING.line_height() + Style::SMALL.line_height();
                let line = Area::new(
                    x,
                    top + (36 - lines) / 2,
                    room,
                    Style::HEADING.line_height(),
                );
                canvas.write_left(line, Style::HEADING, &words, scheme.on_surface);
                let below = Area::new(x, line.bottom(), room, Style::SMALL.line_height());
                canvas.write_left(below, Style::SMALL, &second, scheme.on_surface_quiet);
            }
            None => {
                let line = Area::new(x, top, room, 36);
                canvas.write_left(line, Style::LABEL, &words, scheme.on_surface);
            }
        }
    }

    fn draw_slider(&self, canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let spot = Self::spot(area, SLIDER);
        let track = Area::new(spot.x, spot.y + 4, spot.width, TRACK_HEIGHT);
        let icon_at = |x: i32| Area::new(x, track.y + 9, 22, 22);
        let Some(volume) = self.volume(around) else {
            canvas.round(track, 14, scheme.container_highest, 180);
            let quiet = scheme.on_surface_quiet;
            canvas.icon(icon_at(track.x + 12), 22, Icon::VOLUME_OFF, quiet);
            let words = Area {
                x: track.x + 44,
                width: track.width - 88,
                ..track
            };
            canvas.write_in(words, Style::LABEL, "No sound", quiet);
            return;
        };
        let feel = self.touches.feel(SLIDER, false);
        let handle = track.x + 2 + TRAVEL * i32::from(volume) / 100;
        // The handle gets thinner while it is held.
        let half = 2 - i32::from(feel.press > 128);
        let filled = Area {
            width: handle - half - 6 - track.x,
            ..track
        };
        let rest_from = handle + half + 6;
        let rest = Area {
            x: rest_from,
            width: track.right() - rest_from,
            ..track
        };
        let left = Corners {
            top_left: 14,
            bottom_left: 14,
            top_right: 4,
            bottom_right: 4,
        };
        let right = Corners {
            top_left: 4,
            bottom_left: 4,
            top_right: 14,
            bottom_right: 14,
        };
        // A sliver next to the handle would look like a mistake.
        if filled.width >= 10 {
            canvas.round(filled, left, scheme.primary, 256);
        }
        canvas.round(rest, right, scheme.secondary_container, 256);
        controls::light(canvas, filled, left, scheme.on_primary, feel);
        controls::light(canvas, rest, right, scheme.on_secondary_container, feel);
        // A dot shows where the track ends.
        if rest.width >= 20 {
            let y = track.y + TRACK_HEIGHT / 2;
            canvas.circle(track.right() - 10, y, 3, scheme.on_secondary_container, 256);
        }
        let bar = Area::new(handle - half, spot.y, 2 * half, spot.height);
        canvas.round(bar, 2, scheme.primary, 256);
        let picture = match volume {
            0 => Icon::VOLUME_OFF,
            1..50 => Icon::VOLUME_DOWN,
            _ => Icon::VOLUME_UP,
        };
        // The icon sits in the filled part, or moves over if that gets too short.
        if filled.width >= 44 {
            canvas.icon(icon_at(track.x + 12), 22, picture, scheme.on_primary);
        } else {
            let ink = scheme.on_secondary_container;
            canvas.icon(icon_at(rest.x + 10), 22, picture, ink);
        }
        if self.touches.focus == Some(SLIDER) {
            controls::focus_ring(canvas, spot, 14, scheme);
        }
    }

    /// A pill while it is off, and a rounded square while it is on.
    fn draw_wide(&self, canvas: &mut Canvas, around: &Around, area: Area, which: usize) {
        let scheme = around.scheme;
        let is_on = Self::is_on(which, around);
        let feel = self.touches.feel(which, is_on);
        let spot = Self::spot(area, which);
        let shown = controls::squeeze(spot, feel, 2);
        let radius = controls::part_way(32, 18, feel.on).clamp(12, 32);
        let fill = controls::between(scheme.container_highest, scheme.primary, feel.on);
        let ink = controls::between(scheme.on_surface, scheme.on_primary, feel.on);
        canvas.round(shown, radius, fill, 236);
        controls::light(canvas, shown, radius, ink, feel);
        let devices;
        let (title, detail) = match (which, &around.status.network) {
            (TAILSCALE, _) => (
                "Tailscale",
                match around.status.tailscale {
                    Tailscale::Unused => "Reach your devices from everywhere",
                    Tailscale::Off => "Off",
                    Tailscale::Connecting => "Connecting",
                    Tailscale::SignIn => "Sign in to go on",
                    Tailscale::On(0) => "On",
                    Tailscale::On(1) => "On, with 1 other device",
                    Tailscale::On(count) => {
                        devices = format!("On, with {count} other devices");
                        &devices
                    }
                },
            ),
            (WIFI, Network::Wifi(name)) => ("Wi-Fi", name.as_str()),
            (WIFI, _) => ("Wi-Fi", "Off"),
            (_, Network::Cable) => ("Ethernet", "Connected"),
            (_, _) => ("Ethernet", "Not in use"),
        };
        let icon_area = Area::new(shown.x + 16, shown.y + (shown.height - 22) / 2, 22, 22);
        match (which, &around.status.network) {
            (WIFI, Network::Wifi(_)) => {
                let strength = strength_of(around.status.signal);
                canvas.wifi_strength(icon_area, 22, strength, ink, 256);
            }
            (WIFI, _) => canvas.icon(icon_area, 22, Icon::WIFI_OFF, ink),
            (TAILSCALE, _) => canvas.icon(icon_area, 22, Icon::SHARE, ink),
            _ => canvas.icon(icon_area, 22, Icon::ETHERNET, ink),
        }
        let room = shown.width - 46 - 12;
        let lines = Style::LABEL.line_height() + Style::SMALL.line_height();
        let line = Area::new(
            shown.x + 46,
            shown.y + (shown.height - lines) / 2,
            room,
            Style::LABEL.line_height(),
        );
        canvas.write_left(line, Style::LABEL, title, ink);
        let below = Area::new(line.x, line.bottom(), room, Style::SMALL.line_height());
        let quiet = controls::between(ink, fill, 50);
        canvas.write_left(below, Style::SMALL, detail, quiet);
        if self.touches.focus == Some(which) {
            controls::focus_ring(canvas, spot, radius, scheme);
        }
    }

    fn draw_round(&self, canvas: &mut Canvas, around: &Around, area: Area, which: usize) {
        let scheme = around.scheme;
        let (icons, name) = match which {
            DARK => ((Icon::DARK_MODE, Icon::DARK_MODE_FILL), "Dark"),
            WALLPAPER => ((Icon::WALLPAPER, Icon::WALLPAPER_FILL), "Wallpaper"),
            CALENDAR => ((Icon::CALENDAR_MONTH, Icon::CALENDAR_MONTH), "Calendar"),
            _ => ((Icon::TERMINAL, Icon::TERMINAL_FILL), "Terminal"),
        };
        let spot = Self::spot(area, which);
        let feel: Feel = self.touches.feel(which, Self::is_on(which, around));
        let paint = Paint::tonal(scheme);
        let has_focus = self.touches.focus == Some(which);
        controls::round_button(canvas, spot, icons, paint, feel, has_focus, scheme);
        let label = Area::new(
            spot.x - 11,
            spot.bottom() + 6,
            INNER / 4,
            Style::SMALL.line_height(),
        );
        canvas.write_in(label, Style::SMALL, name, scheme.on_surface);
    }
}

impl Panel for Quick {
    fn area(&self, around: &Around) -> Area {
        let x = around.screen.0 - controls::EDGE - WIDTH;
        Area::new(x, controls::below_bar(), WIDTH, HEIGHT)
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let area = self.area(around);
        let scheme = around.scheme;
        Self::draw_battery(canvas, around, area);
        for (which, icon) in [
            (STYLE, Icon::PALETTE),
            (SETTINGS, Icon::SETTINGS),
            (POWER, Icon::POWER),
        ] {
            controls::round_button(
                canvas,
                Self::spot(area, which),
                (icon, icon),
                Paint::tonal(scheme),
                self.touches.feel(which, false),
                self.touches.focus == Some(which),
                scheme,
            );
        }
        self.draw_slider(canvas, around, area);
        self.draw_wide(canvas, around, area, WIFI);
        self.draw_wide(canvas, around, area, CABLE);
        self.draw_wide(canvas, around, area, TAILSCALE);
        for which in DARK..=TERMINAL {
            self.draw_round(canvas, around, area, which);
        }
    }

    fn step(&mut self, milliseconds: u32, around: &Around) -> bool {
        self.touches
            .step(milliseconds, COUNT, |which| Self::is_on(which, around))
    }

    fn point(&mut self, x: i32, y: i32, is_down: bool, around: &Around) -> (bool, Option<Order>) {
        if is_down && self.touches.held == Some(SLIDER) {
            // Dragging goes on even when the pointer leaves the track.
            let order = self.drag(x, around);
            return (order.is_some(), order);
        }
        let over = self.at(x, y, around);
        (self.touches.point(over), None)
    }

    fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        self.touches.click(at);
        if at == Some(SLIDER) {
            return self.drag(x, around);
        }
        None
    }

    fn release(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        self.dragged = None;
        let at = self.at(x, y, around);
        let which = self.touches.release(at)?;
        Self::act(which, around)
    }

    fn press(&mut self, key: KeyEvent, around: &Around) -> Option<Order> {
        if !key.is_pressed {
            return None;
        }
        self.touches.over = None;
        let place = self
            .touches
            .focus
            .and_then(|focus| ORDER.iter().position(|&which| which == focus));
        let on_slider = self.touches.focus == Some(SLIDER);
        match key.code {
            keys::LEFT | keys::RIGHT if on_slider => {
                let step = if key.code == keys::LEFT { -5 } else { 5 };
                let volume = i32::from(around.status.volume?) + step;
                return Some(Order::SetVolume(volume.clamp(0, 100) as u8));
            }
            keys::LEFT | keys::RIGHT | keys::UP | keys::DOWN | keys::TAB => {
                let backwards = matches!(key.code, keys::LEFT | keys::UP)
                    || (key.code == keys::TAB && key.held & KeyEvent::SHIFT != 0);
                let next = match place {
                    Some(place) if backwards => (place + COUNT - 1) % COUNT,
                    Some(place) => (place + 1) % COUNT,
                    None if backwards => COUNT - 1,
                    None => 0,
                };
                self.touches.focus = Some(ORDER[next]);
            }
            _ if key.code == keys::ENTER || key.character == ' ' => {
                let focus = self.touches.focus?;
                self.touches.tap(focus);
                return Self::act(focus, around);
            }
            _ => {}
        }
        None
    }
}
