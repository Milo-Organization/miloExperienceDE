//! The calendar: today in big letters, and a month to leaf through.

use crate::panels::controls::{self, Paint, Touches};
use crate::panels::panel::{Around, Order, Panel};
use alloc::format;
use uno::calendar::Date;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::keys;
use uno::screen::KeyEvent;
use uno::shapes::Shape;
use uno::text::{self, Style};

const WIDTH: i32 = 340;
const HEIGHT: i32 = 384;
const PADDING: i32 = 20;
const GRID_ROW: i32 = 34;

const BEFORE: usize = 0;
const AFTER: usize = 1;
/// The name of the month, which leads back to today.
const TODAY: usize = 2;
const COUNT: usize = 3;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// The name of a month from 1 to 12.
pub fn month_name(month: u8) -> &'static str {
    MONTHS[usize::from(month.clamp(1, 12)) - 1]
}

/// The name of a day of the week, with 0 for Sunday.
pub fn weekday_name(weekday: u8) -> &'static str {
    WEEKDAYS[usize::from(weekday % 7)]
}

/// The year and month that are `by` months from these.
fn shifted(year: u64, month: u8, by: i32) -> (u64, u8) {
    let count = (year.min(100_000) as i64) * 12 + i64::from(month.clamp(1, 12)) - 1;
    let count = (count + i64::from(by)).max(1970 * 12);
    ((count / 12) as u64, (count % 12) as u8 + 1)
}

fn days_in(year: u64, month: u8) -> i32 {
    let is_leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 => 28 + i32::from(is_leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The weekday of the first of a month, with 0 for Sunday.
fn first_weekday(year: u64, month: u8) -> i32 {
    // Sakamoto's way: count years from March, so that the leap day comes last.
    const SHIFT: [u64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let year = if month < 3 { year - 1 } else { year };
    let shift = SHIFT[usize::from(month.clamp(1, 12)) - 1];
    ((year + year / 4 - year / 100 + year / 400 + shift + 1) % 7) as i32
}

/// Draws the letters of the weekdays and the days of a month, `by` months from
/// today's. Today gets a scalloped shape. `row` is the height of a week.
pub fn draw_grid(canvas: &mut Canvas, around: &Around, area: Area, today: Date, by: i32, row: i32) {
    let scheme = around.scheme;
    let (year, month) = shifted(today.year, today.month, by);
    let style = if row < 30 { Style::SMALL } else { Style::BODY };
    let column = |at: i32| Area::new(area.x + at * area.width / 7, area.y, area.width / 7, row);
    for (at, letter) in ["S", "M", "T", "W", "T", "F", "S"].into_iter().enumerate() {
        let letters = Area {
            height: 20,
            ..column(at as i32)
        };
        canvas.write_in(letters, Style::SMALL, letter, scheme.on_surface_quiet);
    }
    let first = first_weekday(year, month);
    let (last_year, last_month) = shifted(year, month, -1);
    let before = days_in(last_year, last_month);
    let days = days_in(year, month);
    // Always six weeks, so that no month leaves a hole.
    for at in 0..42 {
        let cell = column(at % 7).moved(0, 22 + at / 7 * row);
        let day = at - first + 1;
        let (number, is_inside) = if day < 1 {
            (before + day, false)
        } else if day > days {
            (day - days, false)
        } else {
            (day, true)
        };
        let words = format!("{number}");
        if !is_inside {
            // Days of the months around stay in the back.
            let x = cell.x + (cell.width - text::width(style, &words)) / 2;
            let y = cell.y + (cell.height - style.line_height()) / 2;
            canvas.write_faded(x, y, style, &words, scheme.on_surface_quiet, 110);
            continue;
        }
        let mut color = scheme.on_surface;
        if by == 0 && day == i32::from(today.day) {
            let center = (cell.x + cell.width / 2, cell.y + cell.height / 2);
            canvas.shape(
                center,
                row / 2 + 1,
                Shape::Cookie(8),
                0,
                scheme.primary,
                256,
            );
            color = scheme.on_primary;
        }
        canvas.write_in(cell, style, &words, color);
    }
}

#[derive(Default)]
pub struct Month {
    touches: Touches,
    /// How many months from this one are shown.
    by: i32,
}

impl Month {
    pub fn new() -> Self {
        Self::default()
    }

    fn header_top(area: Area) -> i32 {
        area.y + PADDING + Style::TITLE_LARGE.line_height() + Style::BODY.line_height() + 16
    }

    fn spot(area: Area, which: usize) -> Area {
        let top = Self::header_top(area);
        match which {
            BEFORE => Area::new(area.right() - PADDING - 72, top, 32, 32),
            AFTER => Area::new(area.right() - PADDING - 32, top, 32, 32),
            _ => Area::new(area.x + PADDING - 8, top, 200, 32),
        }
    }

    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        let area = self.area(around);
        (0..COUNT).find(|&which| Self::spot(area, which).contains(x, y))
    }

    fn act(&mut self, which: usize) {
        match which {
            BEFORE => self.by = (self.by - 1).max(-1200),
            AFTER => self.by = (self.by + 1).min(1200),
            _ => self.by = 0,
        }
    }
}

impl Panel for Month {
    /// Next to the clock that opened it: below the one at the top, above the one
    /// in the taskbar.
    fn area(&self, around: &Around) -> Area {
        let anchor = around.anchor;
        let most = (around.screen.0 - controls::EDGE - WIDTH).max(controls::EDGE);
        let middle = anchor.x.saturating_add(anchor.width / 2);
        let x = middle.saturating_sub(WIDTH / 2).clamp(controls::EDGE, most);
        let y = if anchor.y < around.screen.1 / 2 {
            controls::below_bar()
        } else {
            controls::above_taskbar(around.screen.1) - HEIGHT
        };
        Area::new(x, y, WIDTH, HEIGHT)
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let scheme = around.scheme;
        let area = self.area(around);
        let Some(today) = around.status.date else {
            controls::empty(
                canvas,
                area,
                scheme,
                Icon::CALENDAR_MONTH,
                "No date",
                "The clock has not been set",
            );
            return;
        };
        let left = area.x + PADDING;
        let inner = WIDTH - 2 * PADDING;
        let big = Area::new(
            left,
            area.y + PADDING,
            inner,
            Style::TITLE_LARGE.line_height(),
        );
        let weekday = weekday_name(today.weekday);
        canvas.write_left(big, Style::TITLE_LARGE, weekday, scheme.on_surface);
        let below = Area::new(left, big.bottom(), inner, Style::BODY.line_height());
        let month = month_name(today.month);
        let date = format!("{month} {}, {}", today.day, today.year);
        canvas.write_left(below, Style::BODY, &date, scheme.primary);

        let (year, month) = shifted(today.year, today.month, self.by);
        let title = Self::spot(area, TODAY);
        let words = format!("{} {year}", month_name(month));
        let width = text::width(Style::HEADING, &words) + 16;
        let pill = Area { width, ..title };
        let feel = self.touches.feel(TODAY, false);
        controls::light(canvas, pill, 16, scheme.on_surface, feel);
        let inside = Area {
            x: pill.x + 8,
            ..pill
        };
        canvas.write_left(inside, Style::HEADING, &words, scheme.on_surface);
        if self.touches.focus == Some(TODAY) {
            controls::focus_ring(canvas, pill, 16, scheme);
        }
        for (which, icon) in [(BEFORE, Icon::CHEVRON_LEFT), (AFTER, Icon::CHEVRON_RIGHT)] {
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
        let grid = Area::new(
            left - 4,
            Self::header_top(area) + 40,
            inner + 8,
            22 + 6 * GRID_ROW,
        );
        draw_grid(canvas, around, grid, today, self.by, GRID_ROW);
    }

    fn step(&mut self, milliseconds: u32, _around: &Around) -> bool {
        self.touches.step(milliseconds, COUNT, |_| false)
    }

    fn point(&mut self, x: i32, y: i32, _is_down: bool, around: &Around) -> (bool, Option<Order>) {
        let over = self.at(x, y, around);
        (self.touches.point(over), None)
    }

    fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        self.touches.click(at);
        None
    }

    fn release(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        if let Some(which) = self.touches.release(at) {
            self.act(which);
        }
        None
    }

    fn press(&mut self, key: KeyEvent, _around: &Around) -> Option<Order> {
        if !key.is_pressed {
            return None;
        }
        self.touches.over = None;
        match key.code {
            keys::LEFT | keys::PAGE_UP => self.act(BEFORE),
            keys::RIGHT | keys::PAGE_DOWN => self.act(AFTER),
            keys::UP => self.by = (self.by - 12).max(-1200),
            keys::DOWN => self.by = (self.by + 12).min(1200),
            keys::HOME => self.act(TODAY),
            keys::TAB => {
                let by = if key.held & KeyEvent::SHIFT != 0 {
                    -1
                } else {
                    1
                };
                self.touches.walk(by, COUNT);
            }
            keys::ENTER => {
                if let Some(focus) = self.touches.focus {
                    self.touches.tap(focus);
                    self.act(focus);
                }
            }
            _ => {}
        }
        None
    }

    fn wheel(&mut self, lines: i32, _around: &Around) -> bool {
        let before = self.by;
        if lines != 0 {
            self.act(if lines < 0 { BEFORE } else { AFTER });
        }
        before != self.by
    }
}
