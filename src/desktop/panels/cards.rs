//! Cards on the wallpaper: a scalloped clock, the battery and memory, and the
//! month. They are not glass, so that their text is always easy to read.

use crate::panels::controls::{self, Touches};
use crate::panels::month::{self, month_name, weekday_name};
use crate::panels::panel::{Around, Kind, Order};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::motion::Spring;
use uno::shapes::Shape;
use uno::status_icons::BatteryPill;
use uno::text::{self, Font, Style};

/// The width of the column that the cards stand in, at the right.
const WIDTH: i32 = 248;
const GAP: i32 = 16;
const CLOCK: i32 = 212;
const SYSTEM_HEIGHT: i32 = 132;
const MONTH_HEIGHT: i32 = 232;
const DATE_HEIGHT: i32 = 92;
/// Lower screens only get the clock.
const SMALL_SCREEN: i32 = 700;
/// The clock turns this far in a minute, in 1/4096 of a turn.
const TURN: i32 = 34;
const BIG: Style = Style::new(Font::Bold, 66);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Clock,
    System,
    Month,
    Date,
}

pub struct Cards {
    touches: Touches,
    turn: Spring,
    /// The minute that the clock has turned for.
    minute: Option<u8>,
}

impl Default for Cards {
    fn default() -> Self {
        Self::new()
    }
}

/// Which cards there are on this screen, and where.
fn layout(around: &Around) -> Vec<(Card, Area)> {
    let (width, height) = around.screen;
    let left = width - 24 - WIDTH;
    let bottom = controls::above_taskbar(height);
    let mut top = controls::below_bar() + 8;
    let mut cards = Vec::new();
    let mut add = |card: Card, wide: i32, high: i32| {
        let fits = left > 0 && top + high <= bottom;
        if fits {
            cards.push((card, Area::new(left + (WIDTH - wide) / 2, top, wide, high)));
            top += high + GAP;
        }
        fits
    };
    add(Card::Clock, CLOCK, CLOCK);
    if height >= SMALL_SCREEN {
        add(Card::System, WIDTH, SYSTEM_HEIGHT);
        if !add(Card::Month, WIDTH, MONTH_HEIGHT) {
            add(Card::Date, WIDTH, DATE_HEIGHT);
        }
    }
    cards
}

/// One ring with its number inside.
fn draw_gauge(canvas: &mut Canvas, around: &Around, center: (i32, i32), part: i32, color: u32) {
    let scheme = around.scheme;
    let track = scheme.container_highest;
    controls::ring(canvas, center, 34, 8, 1000, track, 256);
    controls::ring(canvas, center, 34, 8, part, color, 256);
    let inside = Area::new(center.0 - 26, center.1 - 12, 52, 24);
    let number = format!("{}%", (part + 5) / 10);
    canvas.write_in(inside, Style::HEADING, &number, scheme.on_surface);
}

/// The name below a ring.
fn draw_name(canvas: &mut Canvas, around: &Around, center: (i32, i32), name: &str) {
    let below = Area::new(
        center.0 - 56,
        center.1 + 40,
        112,
        Style::SMALL.line_height(),
    );
    canvas.write_in(below, Style::SMALL, name, around.scheme.on_surface_quiet);
}

/// How much of the memory is used, of 1000.
fn memory_part(around: &Around) -> i32 {
    let status = around.status;
    if status.memory_total == 0 {
        return 0;
    }
    let part = u128::from(status.memory_used) * 1000 / u128::from(status.memory_total);
    part.min(1000) as i32
}

/// An amount of memory for people.
fn amount(bytes: u64) -> String {
    let megabytes = bytes >> 20;
    if megabytes >= 1024 {
        let tenths = (megabytes * 10 + 512) / 1024;
        format!("{}.{} GB", tenths / 10, tenths % 10)
    } else {
        format!("{megabytes} MB")
    }
}

impl Cards {
    pub fn new() -> Self {
        Self {
            touches: Touches::default(),
            turn: Spring::new(0, 70, 90),
            minute: None,
        }
    }

    pub fn areas(&self, around: &Around) -> Vec<Area> {
        layout(around).into_iter().map(|(_, area)| area).collect()
    }

    pub fn draw(&self, canvas: &mut Canvas, around: &Around) {
        for (at, (card, area)) in layout(around).into_iter().enumerate() {
            if area.inside(-16).overlap(&canvas.clip).is_empty() {
                continue;
            }
            let feel = self.touches.feel(at, false);
            let shown = controls::squeeze(area, feel, 3);
            if card == Card::Clock {
                self.draw_clock(canvas, around, shown);
                continue;
            }
            let scheme = around.scheme;
            canvas.round(shown, 28, scheme.container, 256);
            controls::light(canvas, shown, 28, scheme.on_surface, feel);
            match card {
                Card::System => Self::draw_system(canvas, around, area),
                Card::Month => Self::draw_month(canvas, around, area),
                _ => Self::draw_date(canvas, around, area),
            }
        }
    }

    /// Moves things, and says whether something still moves.
    pub fn step(&mut self, milliseconds: u32, around: &Around) -> bool {
        let cards = layout(around);
        let (x, y) = around.pointer;
        let over = cards.iter().position(|(_, area)| area.contains(x, y));
        self.touches.point(over);
        let mut moving = self.touches.step(milliseconds, cards.len(), |_| false);
        if let Some(date) = around.status.date
            && self.minute != Some(date.minute)
        {
            if self.minute.is_some() {
                self.turn.go_to(self.turn.target().saturating_add(TURN));
            }
            self.minute = Some(date.minute);
        }
        moving |= self.turn.step(milliseconds);
        moving
    }

    pub fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let (at, card) = layout(around)
            .into_iter()
            .enumerate()
            .find_map(|(at, (card, area))| area.contains(x, y).then_some((at, card)))?;
        self.touches.tap(at);
        Some(match card {
            Card::System => Order::Start("monitor", ""),
            _ => Order::Open(Kind::Month),
        })
    }

    fn draw_clock(&self, canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let center = (area.x + area.width / 2, area.y + area.height / 2);
        let turn = self.turn.value().rem_euclid(4096);
        let radius = area.width / 2;
        // A soft shadow, and a color that no shape of the wallpaper has, so
        // that it never melts into what drifts behind it.
        for wider in 1..=5 {
            let below = (center.0, center.1 + 4);
            let size = radius + 2 * wider - 2;
            canvas.shape(below, size, Shape::Cookie(12), turn, 0, 14);
        }
        let face = scheme.on_primary_container;
        canvas.shape(center, radius, Shape::Cookie(12), turn, face, 256);
        let ink = scheme.primary_container;
        let date = around.status.date;
        let (hours, minutes) = match date {
            Some(date) => (format!("{:02}", date.hour), format!("{:02}", date.minute)),
            None => (String::from("--"), String::from("--")),
        };
        // The digits are as high as capitals. These are their tops.
        let digits = BIG.size * 716 / 1000;
        let above = BIG.ascent() - digits;
        let first = center.1 - digits - 14;
        for (top, words, color) in [
            (first, &hours, ink),
            (
                first + digits + 10,
                &minutes,
                controls::between(ink, face, 80),
            ),
        ] {
            let x = center.0 - text::width(BIG, words) / 2;
            canvas.write(x, top - above, BIG, words, color);
        }
        if let Some(date) = date {
            let month = &month_name(date.month)[..3];
            let words = format!("{}, {month} {}", date.weekday_name(), date.day);
            let line = Area::new(
                area.x,
                first + 2 * digits + 20,
                area.width,
                Style::LABEL.line_height(),
            );
            canvas.write_in(line, Style::LABEL, &words, ink);
        }
    }

    fn draw_system(canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let status = around.status;
        let memory = memory_part(around);
        let height = area.y + 52;
        match status.battery {
            Some(percent) => {
                let percent = percent.min(100);
                let color = if percent <= 20 && !status.is_charging {
                    scheme.error
                } else {
                    scheme.primary
                };
                let left = (area.x + area.width / 4 + 4, height);
                draw_gauge(canvas, around, left, i32::from(percent) * 10, color);
                // The small battery beside the name.
                let pill = BatteryPill {
                    percent,
                    is_charging: status.is_charging,
                    shows_number: false,
                };
                let name = if status.is_charging {
                    "Charging"
                } else {
                    "Battery"
                };
                let (wide, high) = pill.size(11);
                let total = wide + 5 + text::width(Style::SMALL, name);
                let x = left.0 - total / 2;
                let y = left.1 + 40 + (Style::SMALL.line_height() - high) / 2;
                canvas.battery_pill(x, y, high, &pill, scheme.on_surface_quiet, 256);
                let rest = (left.0 + (wide + 5) / 2, left.1);
                draw_name(canvas, around, rest, name);
                let right = (area.right() - area.width / 4 - 4, height);
                draw_gauge(canvas, around, right, memory, scheme.tertiary);
                draw_name(canvas, around, right, "Memory");
            }
            None => {
                let left = (area.x + 66, height);
                draw_gauge(canvas, around, left, memory, scheme.tertiary);
                draw_name(canvas, around, left, "Memory");
                let room = area.width - 132;
                let used = Area::new(area.x + 120, area.y + 40, room, Style::TITLE.line_height());
                let words = amount(status.memory_used);
                canvas.write_left(used, Style::TITLE, &words, scheme.on_surface);
                let total = format!("of {} in use", amount(status.memory_total));
                let below = Area::new(used.x, used.bottom(), room, Style::SMALL.line_height());
                canvas.write_left(below, Style::SMALL, &total, scheme.on_surface_quiet);
            }
        }
    }

    fn draw_month(canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let Some(today) = around.status.date else {
            Self::draw_date(canvas, around, area);
            return;
        };
        let title = Area::new(
            area.x + 20,
            area.y + 16,
            area.width - 40,
            Style::HEADING.line_height(),
        );
        let words = format!("{} {}", month_name(today.month), today.year);
        canvas.write_left(title, Style::HEADING, &words, scheme.on_surface);
        let grid = Area::new(
            area.x + 12,
            title.bottom() + 8,
            area.width - 24,
            22 + 6 * 25,
        );
        month::draw_grid(canvas, around, grid, today, 0, 25);
    }

    fn draw_date(canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let Some(date) = around.status.date else {
            let color = scheme.on_surface_quiet;
            canvas.write_in(area, Style::BODY, "The clock is not set", color);
            return;
        };
        let badge = (area.x + 50, area.y + area.height / 2);
        let fill = scheme.tertiary_container;
        canvas.shape(badge, 32, Shape::Cookie(8), 0, fill, 256);
        let number = Area::new(badge.0 - 30, badge.1 - 18, 60, 36);
        let day = format!("{}", date.day);
        let ink = scheme.on_tertiary_container;
        canvas.write_in(number, Style::TITLE_LARGE, &day, ink);
        let room = area.width - 116;
        let first = Area::new(
            area.x + 96,
            area.y + area.height / 2 - 22,
            room,
            Style::TITLE.line_height(),
        );
        let weekday = weekday_name(date.weekday);
        canvas.write_left(first, Style::TITLE, weekday, scheme.on_surface);
        let second = Area::new(first.x, first.bottom(), room, Style::LABEL.line_height());
        let words = format!("{} {}", month_name(date.month), date.year);
        canvas.write_left(second, Style::LABEL, &words, scheme.on_surface_quiet);
    }
}
