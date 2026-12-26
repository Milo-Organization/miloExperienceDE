//! Draws what is on the glass of the taskbar.

use super::{HEIGHT, Hit, ICON, Layout, Taskbar};
use crate::look::milo;
use crate::panels::apps;
use uno::calendar::Date;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::text::{self, Style};

/// What the taskbar shows besides its own movement.
pub struct View<'a> {
    pub layout: &'a Layout,
    pub taskbar: &'a Taskbar,
    pub scheme: &'a Scheme,
    /// The app of the window that gets what is typed.
    pub active: Option<usize>,
    pub is_launcher_open: bool,
    pub date: Option<Date>,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn middle(area: Area, width: i32, height: i32) -> Area {
    Area::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

pub fn draw(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        taskbar,
        scheme,
        ..
    } = *view;
    start(canvas, view);
    let (center, stretch, alpha) = taskbar.pill();
    if alpha > 0 {
        let pill = Area::new(
            center - 22 - stretch / 2,
            layout.bar.y + 5,
            44 + stretch,
            42,
        );
        canvas.round(pill, 14, scheme.secondary_container, alpha * 7 / 8);
    }
    if let Some(line) = layout.line {
        canvas.round(line, 1, scheme.on_surface, 60);
    }
    for &(app, place) in &layout.items {
        let info = &apps::ALL[app];
        let size = (ICON + taskbar.growth(Hit::App(app))).min(place.width - 2);
        let badge = middle(place, size, size);
        let (fill, on) = scheme.accent(info.accent);
        canvas.round(badge, size / 3, fill, 256);
        canvas.icon(badge, size * 5 / 9, info.icon_filled, on);
        if taskbar.hover == Some(Hit::App(app)) {
            canvas.round(badge, size / 3, 0x00FF_FFFF, 28);
        }
        if taskbar.running.contains(&app) {
            let is_active = view.active == Some(app);
            let width = if is_active { 18 } else { 8 };
            let line = Area::new(
                place.x + (place.width - width) / 2,
                place.bottom() - 5,
                width,
                3,
            );
            let color = if is_active {
                scheme.primary
            } else {
                scheme.on_surface_quiet
            };
            canvas.round(line, 2, color, 256);
        }
    }
    tray(canvas, view);
    clock(canvas, view);
}

/// The button with Milo on it.
fn start(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        taskbar,
        scheme,
        ..
    } = *view;
    let area = Area::new(layout.milo.x, layout.milo.y, layout.milo.width, HEIGHT);
    let side = 38 + taskbar.growth(Hit::Milo);
    milo::draw(canvas, area, side, scheme);
    if view.is_launcher_open {
        let ring = middle(area, side + 6, side + 6);
        canvas.round_line(ring, side * 3 / 10 + 3, 2, scheme.primary, 256);
    }
}

fn tray(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        taskbar,
        scheme,
        ..
    } = *view;
    if layout.tray.width <= 0 {
        return;
    }
    canvas.round(layout.tray, i32::MAX / 2, scheme.on_surface, 22);
    for &(app, place) in &layout.tray_items {
        let info = &apps::ALL[app];
        let size = 24 + taskbar.growth(Hit::Tray(app)) / 2;
        let badge = middle(place, size, size);
        let (fill, on) = scheme.accent(info.accent);
        canvas.round(badge, size / 3, fill, 256);
        canvas.icon(badge, size * 2 / 3, info.icon_filled, on);
        if view.active == Some(app) {
            let line = Area::new(place.x + place.width / 2 - 6, place.bottom() - 3, 12, 3);
            canvas.round(line, 2, scheme.primary, 256);
        }
    }
    if layout.more > 0 {
        let x = layout.tray.right() - super::TRAY_PLACE - super::TRAY_PADDING;
        let area = Area::new(x, layout.tray.y, super::TRAY_PLACE, layout.tray.height);
        let count = alloc::format!("+{}", layout.more);
        canvas.write_in(area, Style::SMALL, &count, scheme.on_surface_quiet);
    }
}

fn clock(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        taskbar,
        scheme,
        ..
    } = *view;
    if taskbar.hover == Some(Hit::Clock) {
        let area = layout.clock.inside(5);
        canvas.round(area, 14, scheme.on_surface, 24);
    }
    let Some(date) = view.date else {
        return;
    };
    let time = alloc::format!("{:02}:{:02}", date.hour, date.minute);
    let month = MONTHS[usize::from(date.month.clamp(1, 12) - 1)];
    let day = alloc::format!("{} {} {}", date.weekday_name(), date.day, month);
    let area = layout.clock;
    let top = Area::new(area.x, area.y + 9, area.width - 10, 17);
    let below = Area::new(area.x, area.y + 26, area.width - 10, 17);
    for (line, text, color) in [
        (top, &time, scheme.on_surface),
        (below, &day, scheme.on_surface_quiet),
    ] {
        let width = text::width(Style::SMALL, text).min(line.width);
        let right = Area::new(line.right() - width, line.y, width, line.height);
        canvas.write_left(right, Style::SMALL, text, color);
    }
}

/// The name above the icon under the pointer: where it goes and what it says.
pub fn label(view_layout: &Layout, taskbar: &Taskbar) -> Option<(Area, &'static str)> {
    if !taskbar.label_shown {
        return None;
    }
    let (app, list) = match taskbar.hover? {
        Hit::App(app) => (app, &view_layout.items),
        Hit::Tray(app) => (app, &view_layout.tray_items),
        _ => return None,
    };
    let &(_, place) = list.iter().find(|(other, _)| *other == app)?;
    let name = apps::ALL[app].name;
    let width = text::width(Style::LABEL, name) + 28;
    let bar = view_layout.bar;
    let x = (place.x + place.width / 2 - width / 2)
        .min(bar.right() - width)
        .max(bar.x);
    Some((Area::new(x, view_layout.bar.y - 40, width, 30), name))
}
