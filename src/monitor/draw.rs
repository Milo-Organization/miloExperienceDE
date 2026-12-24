//! How the task manager looks.

use super::tasks::{Order, PAST, Task, WHOLE};
use super::{Monitor, Target};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};
use uno::widgets::{Button, Kind, Scroll, Ui, group_corners};

const SIDE: i32 = 20;
const CARD: i32 = 124;
const HEAD: i32 = 32;
const ROW: i32 = 40;
const FOOT: i32 = 60;

/// Bytes as a number with a unit that fits.
fn size(bytes: u64) -> String {
    let kibibytes = bytes >> 10;
    if kibibytes < 1024 {
        format!("{kibibytes} KiB")
    } else if kibibytes < 100 * 1024 {
        format!("{}.{} MiB", kibibytes >> 10, (kibibytes % 1024) * 10 / 1024)
    } else if kibibytes < 4 << 20 {
        format!("{} MiB", kibibytes >> 10)
    } else {
        let mebibytes = kibibytes >> 10;
        format!("{}.{} GiB", mebibytes >> 10, (mebibytes % 1024) * 10 / 1024)
    }
}

/// Thousandths as percent, exact if it is little.
fn percent(share: u64) -> String {
    match share {
        0 => "0 %".into(),
        1..100 => format!("{}.{} %", share / 10, share % 10),
        _ => format!("{} %", share / 10),
    }
}

/// Where the columns end, but for the name, which starts at the left.
struct Columns {
    user: i32,
    processor: i32,
    memory: i32,
}

impl Monitor {
    fn columns(&self) -> Columns {
        let right = self.size.width - SIDE - 16;
        Columns {
            user: right - 310,
            processor: right - 110,
            memory: right,
        }
    }

    fn card(&self, place: i32) -> Area {
        let width = (self.size.width - 2 * SIDE - 12) / 2;
        Area::new(SIDE + place * (width + 12), 12, width, CARD)
    }

    /// The part that the rows are in, and how many fit.
    pub fn list(&self) -> (Area, Scroll) {
        let top = 12 + CARD + 8 + HEAD;
        let height = (self.size.height - top - FOOT).max(0);
        let area = Area::new(SIDE, top, self.size.width - 2 * SIDE, height);
        let total = self.tasks.all.len();
        let shown = ((height + 2) / (ROW + 2)).max(1) as usize;
        let scroll = Scroll {
            total,
            shown,
            first: self.first.min(total.saturating_sub(shown)),
        };
        (area, scroll)
    }

    pub fn bar(&self) -> Area {
        let (area, _) = self.list();
        Area::new(area.right() + 4, area.y, 12, area.height)
    }

    fn head(&self, order: Order) -> Area {
        let columns = self.columns();
        let y = 12 + CARD + 8;
        let (from, to) = match order {
            Order::Name => (SIDE, columns.user - 8),
            Order::User => (columns.user - 8, columns.processor - 100),
            Order::Processor => (columns.processor - 100, columns.processor + 10),
            Order::Memory => (columns.processor + 10, columns.memory + 16),
        };
        Area::new(from, y, to - from, HEAD - 4)
    }

    fn stop_button(&self) -> (Button<'static>, Area) {
        let mut button = Button::new("Stop", Kind::Filled);
        let task = self.chosen.and_then(|id| self.tasks.find(id));
        button.is_off = !task.is_some_and(|task| task.is_program);
        let width = button.width();
        let area = Area::new(
            self.size.width - SIDE - width,
            self.size.height - FOOT + 12,
            width,
            36,
        );
        (button, area)
    }

    pub fn target(&self, x: i32, y: i32) -> Option<Target> {
        let (button, area) = self.stop_button();
        if !button.is_off && area.contains(x, y) {
            return Some(Target::Stop);
        }
        for order in [Order::Name, Order::User, Order::Processor, Order::Memory] {
            if self.head(order).contains(x, y) {
                return Some(Target::Sort(order));
            }
        }
        let (list, scroll) = self.list();
        if scroll.total > scroll.shown && self.bar().contains(x, y) {
            return Some(Target::ScrollBar);
        }
        let tasks = self.tasks.all.iter().skip(scroll.first).take(scroll.shown);
        tasks
            .enumerate()
            .find(|&(row, _)| row_area(list, row).contains(x, y))
            .map(|(_, task)| Target::Task(task.id))
    }

    pub fn draw_all(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        canvas.fill(self.size, scheme.surface);
        let tasks = &self.tasks;
        let share = tasks.processor.back().copied().unwrap_or(0);
        let threads = match tasks.processors {
            1 => "1 thread".into(),
            count => format!("{count} threads"),
        };
        let (total, free) = tasks.memory_now;
        let used = size(total.saturating_sub(free));
        let all = format!("of {}", size(total));
        draw_card(
            canvas,
            ui,
            self.card(0),
            ("Processor", &percent(share), &threads),
            &tasks.processor,
            scheme.primary,
        );
        draw_card(
            canvas,
            ui,
            self.card(1),
            ("Memory", &used, &all),
            &tasks.memory,
            scheme.tertiary,
        );
        self.draw_heads(canvas, ui);
        let (list, scroll) = self.list();
        let count = scroll.shown.min(scroll.total - scroll.first);
        let shown = tasks.all.iter().skip(scroll.first).take(count);
        for (row, task) in shown.enumerate() {
            self.draw_task(canvas, ui, row_area(list, row), task, (row, count));
        }
        let touch = self.hover.touch(Target::ScrollBar);
        scroll.draw(canvas, ui, self.bar(), touch);
        self.draw_foot(canvas, ui);
    }

    fn draw_heads(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        let columns = self.columns();
        for (order, name, right) in [
            (Order::Name, "Name", None),
            (Order::User, "User", None),
            (Order::Processor, "Processor", Some(columns.processor)),
            (Order::Memory, "Memory", Some(columns.memory)),
        ] {
            let area = self.head(order);
            let is_on = self.tasks.order == order;
            let mut color = scheme.on_surface_quiet;
            if is_on || self.hover.over() == Some(Target::Sort(order)) {
                color = scheme.primary;
            }
            let style = Style::LABEL;
            let width = text::width(style, name);
            let x = match (right, order) {
                (Some(right), _) => right - width,
                (None, Order::Name) => SIDE + 16,
                _ => columns.user,
            };
            let place = Area::new(x, area.y, width + 2, area.height);
            canvas.write_left(place, style, name, color);
            if is_on {
                canvas.round(Area::new(x, area.bottom() - 3, width, 2), 1, color, 256);
            }
        }
    }

    fn draw_task(
        &self,
        canvas: &mut Canvas,
        ui: &Ui,
        area: Area,
        task: &Task,
        (row, count): (usize, usize),
    ) {
        let scheme = &ui.scheme;
        let is_chosen = self.chosen == Some(task.id);
        let (color, on) = if is_chosen {
            (scheme.secondary_container, scheme.on_secondary_container)
        } else {
            (scheme.container, scheme.on_surface)
        };
        let quiet = if is_chosen {
            on
        } else {
            scheme.on_surface_quiet
        };
        let corners = group_corners(row, count);
        let touch = self.hover.touch(Target::Task(task.id));
        canvas.round(area, corners, ui.touched(color, on, touch), 256);
        // The part of the processor that it uses, as light behind the row.
        let width = (i64::from(area.width) * task.share.min(WHOLE) as i64 / WHOLE as i64) as i32;
        if width > 0 {
            let clip = canvas.clip;
            canvas.clip = clip.overlap(&Area::new(area.x, area.y, width, area.height));
            canvas.round(area, corners, scheme.primary, 44);
            canvas.clip = clip;
        }
        let columns = self.columns();
        let name = Area::new(area.x + 16, area.y, columns.user - area.x - 32, area.height);
        let title = if task.is_program { on } else { quiet };
        canvas.write_left(name, Style::BODY, &task.name, title);
        let user = match (task.is_program, task.has_root) {
            (false, _) => "kernel".into(),
            (true, true) => format!("{}, as root", task.user),
            (true, false) => task.user.clone(),
        };
        let place = Area::new(
            columns.user,
            area.y,
            columns.processor - 70 - columns.user,
            area.height,
        );
        canvas.write_left(place, Style::BODY, &user, quiet);
        let y = area.y + (area.height - Style::BODY.line_height()) / 2;
        let mut write = |right: i32, words: &str, color| {
            let width = text::width(Style::BODY, words);
            canvas.write(right - width, y, Style::BODY, words, color);
        };
        let strong = if task.share == 0 { quiet } else { on };
        write(columns.processor, &percent(task.share), strong);
        if task.is_program {
            write(columns.memory, &size(task.memory), on);
        }
    }

    fn draw_foot(&self, canvas: &mut Canvas, ui: &Ui) {
        let (mut button, area) = self.stop_button();
        button.icon = None;
        button.touch = self.hover.touch(Target::Stop);
        button.draw(canvas, ui, area);
        let programs = self.tasks.all.iter().filter(|task| task.is_program);
        let count = match programs.count() {
            1 => "1 program is running".into(),
            count => format!("{count} programs are running"),
        };
        let words = if self.message.is_empty() {
            &count
        } else {
            &self.message
        };
        let place = Area::new(SIDE + 16, area.y, area.x - SIDE - 32, area.height);
        let quiet = ui.scheme.on_surface_quiet;
        canvas.write_left(place, Style::BODY, words, quiet);
    }
}

fn row_area(list: Area, row: usize) -> Area {
    let y = list.y + row as i32 * (ROW + 2);
    Area::new(list.x, y, list.width, ROW)
}

/// A card with a number, and a picture of how it was in the last minute.
fn draw_card(
    canvas: &mut Canvas,
    ui: &Ui,
    area: Area,
    (title, number, text): (&str, &str, &str),
    past: &VecDeque<u64>,
    color: u32,
) {
    let scheme = &ui.scheme;
    canvas.round(area, 24, scheme.container, 256);
    let clip = canvas.clip;
    canvas.clip = clip.overlap(&area);
    draw_past(canvas, area, past, color);
    canvas.clip = clip;
    let icon = match title {
        "Memory" => Icon::MEMORY,
        _ => Icon::SPEED,
    };
    let place = Area::new(area.x + 18, area.y + 14, 20, 20);
    canvas.icon(place, 20, icon, color);
    let x = area.x + 46;
    let style = Style::LABEL;
    canvas.write(x, area.y + 15, style, title, scheme.on_surface_quiet);
    let y = area.y + 38;
    let end = canvas.write(
        area.x + 18,
        y,
        Style::TITLE_LARGE,
        number,
        scheme.on_surface,
    );
    let y = y + Style::TITLE_LARGE.ascent() - Style::BODY.ascent();
    canvas.write(end + 8, y, Style::BODY, text, scheme.on_surface_quiet);
}

/// A line that goes up and down, with light below it. The newest value is at the
/// right.
fn draw_past(canvas: &mut Canvas, area: Area, past: &VecDeque<u64>, color: u32) {
    if past.len() < 2 {
        return;
    }
    // The bottom corners are round, so the line stays a bit above.
    let (bottom, most) = (area.bottom() - 6, i64::from(area.height - 78));
    // In 1/256 pixels.
    let height_at = |x: i32| {
        let steps = (PAST - 1) as i64;
        let place = i64::from(x) * steps * 256 / i64::from(area.width.max(1));
        let from_right = steps * 256 - place;
        let newest = past.len() as i64 - 1;
        let at = newest * 256 - from_right;
        if at < 0 {
            return None;
        }
        let (index, part) = ((at / 256) as usize, at % 256);
        let one = past[index] as i64;
        let two = past.get(index + 1).map_or(one, |value| *value as i64);
        let value = one * 256 + (two - one) * part;
        Some(value * most / WHOLE as i64)
    };
    let corners = 24;
    for x in 0..area.width {
        let Some(height) = height_at(x) else {
            continue;
        };
        let next = height_at(x + 1).unwrap_or(height);
        let (low, high) = (height.min(next), height.max(next) + 2 * 256);
        // Not outside of the round corners.
        let from_side = x.min(area.width - 1 - x);
        let cut = if from_side < corners {
            let away = corners - from_side;
            corners - (corners * corners - away * away).max(0).isqrt()
        } else {
            0
        };
        let column = |top: i32, bottom: i32| {
            let bottom = bottom.min(area.bottom() - cut);
            Area::new(area.x + x, top, 1, (bottom - top).max(0))
        };
        let top = bottom - (low / 256) as i32;
        canvas.shade(column(top, area.bottom()), color, 40);
        // The line itself, with soft ends.
        let first = bottom - (high / 256) as i32;
        canvas.shade(column(first, top), color, 256);
        let above = (high % 256) as u32;
        canvas.shade(column(first - 1, first), color, above);
    }
}
