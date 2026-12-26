//! Draws what is on the glass of the top bar.

use super::{
    BATTERY_HEIGHT, GAP_BETWEEN, Hit, Island, Layout, Widget, battery_pill, battery_text,
    time_style, time_texts, widgets,
};
use crate::bars::status::{Network, Status};
use crate::panels::apps;
use crate::panels::choices::BatteryNumber;
use crate::panels::controls;
use alloc::format;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::status_icons::strength_of;
use uno::text::{self, Style};

pub struct View<'a> {
    pub layout: &'a Layout,
    pub scheme: &'a Scheme,
    pub status: &'a Status,
    pub island: &'a Island,
    pub new_messages: usize,
    pub hover: Option<Hit>,
    pub number: BatteryNumber,
}

pub fn draw(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        scheme,
        status,
        ..
    } = *view;
    if let Some(hit) = view.hover.filter(|&hit| hit != Hit::Island) {
        canvas.round(layout.area(hit), i32::MAX / 2, scheme.on_surface, 28);
    }
    let (time, date) = time_texts(status);
    let area = layout.time;
    let x = area.x + 12;
    let style = time_style();
    let left = Area::new(x, area.y, area.width - 12, area.height);
    canvas.write_left(left, style, &time, scheme.on_surface);
    let after = x + text::width(style, &time) + 8;
    let right = Area::new(after, area.y, area.right() - after, area.height);
    canvas.write_left(right, Style::SMALL, &date, scheme.on_surface_quiet);

    island(canvas, view);
    if let Some(name) = &status.layout {
        canvas.write_in(layout.keyboard, Style::LABEL, name, scheme.on_surface);
    }
    battery(canvas, view);
    quick(canvas, view);
    canvas.icon(layout.info, 18, Icon::INFO, scheme.on_surface);
}

fn island(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        scheme,
        status,
        ..
    } = *view;
    let area = layout.island;
    let is_over = view.hover == Some(Hit::Island);
    if view.island.is_grown()
        && let Some(note) = &view.island.note
    {
        canvas.round(area, i32::MAX / 2, scheme.secondary_container, 256);
        if is_over {
            canvas.round(area, i32::MAX / 2, scheme.on_surface, 20);
        }
        let badge = Area::new(area.x + 3, area.y + 3, 20, 20);
        match note.app {
            Some(app) => {
                let app = &apps::ALL[app.min(apps::ALL.len() - 1)];
                let (fill, on) = scheme.accent(app.accent);
                canvas.round(badge, 10, fill, 256);
                canvas.icon(badge, 13, app.icon_filled, on);
            }
            None => {
                canvas.round(badge, 10, scheme.primary, 256);
                canvas.icon(badge, 16, Icon::INFO_FILL, scheme.on_primary);
            }
        }
        let room = Area::new(badge.right() + 8, area.y, area.width - 44, area.height);
        canvas.write_left(
            room,
            Style::LABEL,
            &note.text,
            scheme.on_secondary_container,
        );
        return;
    }
    // While it grows or shrinks, the small pills stay inside of its width.
    let clip = canvas.clip;
    canvas.clip = clip.overlap(&area);
    let list = widgets(status);
    let mut x = area.x;
    for widget in list {
        let pill = Area::new(
            x,
            area.y,
            widget.width(status, view.new_messages),
            area.height,
        );
        x = pill.right() + GAP_BETWEEN;
        let alpha = if is_over { 44 } else { 22 };
        canvas.round(pill, i32::MAX / 2, scheme.on_surface, alpha);
        match widget {
            Widget::Bell => bell(canvas, view, pill),
            Widget::Memory => {
                let center = (pill.x + pill.width / 2, pill.y + pill.height / 2);
                controls::ring(canvas, center, 8, 3, 1000, scheme.on_surface, 50);
                let used = status.memory_used * 1000 / status.memory_total.max(1);
                controls::ring(canvas, center, 8, 3, used as i32, scheme.primary, 256);
            }
            Widget::Wifi => {
                if let Network::Wifi(name) = &status.network {
                    canvas.write_in(pill.inside(2), Style::SMALL, name, scheme.on_surface);
                }
            }
            Widget::Muted => canvas.icon(pill, 16, Icon::VOLUME_OFF, scheme.on_surface),
        }
    }
    canvas.clip = clip;
}

fn bell(canvas: &mut Canvas, view: &View, pill: Area) {
    let scheme = view.scheme;
    let room = Area::new(pill.x + 7, pill.y, 20, pill.height);
    canvas.icon(room, 17, Icon::BELL, scheme.on_surface);
    if view.new_messages > 0 {
        let badge = Area::new(pill.x + 27, pill.y + 5, 18, 16);
        canvas.round(badge, i32::MAX / 2, scheme.primary, 256);
        let count = format!("{}", view.new_messages.min(99));
        let style = Style::new(Style::SMALL.font, 11);
        canvas.write_in(badge, style, &count, scheme.on_primary);
    }
}

fn battery(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        scheme,
        status,
        ..
    } = *view;
    let Some(pill) = battery_pill(status, view.number) else {
        return;
    };
    let area = layout.battery;
    let (width, height) = pill.size(BATTERY_HEIGHT);
    let y = area.y + (area.height - height) / 2;
    canvas.battery_pill(area.x + 6, y, BATTERY_HEIGHT, &pill, scheme.on_surface, 256);
    if let Some(text) = battery_text(status, view.number) {
        let x = area.x + 6 + width + 6;
        let room = Area::new(x, area.y, area.right() - x, area.height);
        canvas.write_left(room, Style::LABEL, &text, scheme.on_surface);
    }
}

fn quick(canvas: &mut Canvas, view: &View) {
    let View {
        layout,
        scheme,
        status,
        ..
    } = *view;
    let area = layout.quick;
    canvas.round(area, i32::MAX / 2, scheme.on_surface, 22);
    let cell = |x: i32| Area::new(area.x + x, area.y, 22, area.height);
    match status.network {
        Network::Wifi(_) => {
            let strength = strength_of(status.signal);
            canvas.wifi_strength(cell(9), 18, strength, scheme.on_surface, 256);
        }
        Network::Cable => canvas.icon(cell(9), 17, Icon::ETHERNET, scheme.on_surface),
        Network::None => canvas.icon(cell(9), 17, Icon::WIFI_OFF, scheme.on_surface),
    }
    let volume = match status.volume {
        None | Some(0) => Icon::VOLUME_OFF,
        Some(1..=50) => Icon::VOLUME_DOWN,
        _ => Icon::VOLUME_UP,
    };
    canvas.icon(cell(35), 17, volume, scheme.on_surface);
}
