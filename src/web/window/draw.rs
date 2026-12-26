//! Draws the window: the page, and the bar with the address above it.

use super::tab::Tab;
use super::view::View;
use crate::Target;
use crate::pages::address::Address;
use crate::paint::surface::Surface;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};
use uno::widgets::{Hover, IconButton, Scroll, Touch, Ui};

/// The height of the strip with the tabs, and of the bar below it.
pub const TABS: i32 = 42;
pub const BAR: i32 = 60;
/// Where the page starts.
pub const TOP: i32 = TABS + BAR;
const BUTTON: i32 = 40;

pub fn page_area(window: Area) -> Area {
    Area::new(0, TOP, window.width, (window.height - TOP).max(0))
}

pub fn scroll_bar(window: Area) -> Area {
    Area::new(
        window.width - 14,
        TOP + 4,
        12,
        (window.height - TOP - 8).max(0),
    )
}

pub fn scroll_of(view: &View, window: Area) -> Scroll {
    Scroll {
        total: view.list.height.max(0) as usize,
        shown: page_area(window).height.max(0) as usize,
        first: view.scroll.max(0) as usize,
    }
}

pub fn button_area(target: Target) -> Area {
    let place = match target {
        Target::Back => 0,
        Target::Forward => 1,
        _ => 2,
    };
    Area::new(
        12 + place * (BUTTON + 4),
        TABS + (BAR - BUTTON) / 2,
        BUTTON,
        BUTTON,
    )
}

pub fn field_area(window: Area) -> Area {
    let x = button_area(Target::Reload).right() + 8;
    Area::new(
        x,
        TABS + (BAR - BUTTON) / 2,
        (window.width - x - 14).max(0),
        BUTTON,
    )
}

const NOT_SECURE: &str = "Not secure";
/// Nobody sees this, but a text after it goes from left to right.
const LEFT_TO_RIGHT: char = '\u{200E}';

/// The start of the address, which says whether the connection is secure.
pub fn site_area(window: Area, address: &Address) -> Area {
    let area = field_area(window);
    let width = if address.is_secure {
        34
    } else {
        text::width(Style::BODY, NOT_SECURE) + 18
    };
    Area::new(area.x + 6, area.y + 5, width, area.height - 10)
}

/// Draws everything above the downloads. `pixels` has at least this many rows.
pub fn draw(pixels: &mut [u32], size: (i32, i32), ui: &Ui, tab: &mut Tab, hover: &Hover<Target>) {
    let window = Area::new(0, 0, size.0, size.1);
    let scheme = &ui.scheme;
    let area = page_area(window);
    let mut view = tab.view.as_mut();
    let is_page = view.as_ref().is_some_and(|view| view.problem.is_none());
    if let Some(view) = view.as_mut().filter(|_| is_page) {
        view.accent = (scheme.primary, scheme.on_primary);
        draw_page(pixels, size, view, area);
    }
    let view = tab.view.as_ref();
    let mut canvas = Canvas::new(pixels, size.0 as u32, size.1 as u32);
    let canvas = &mut canvas;
    match view {
        Some(view) if is_page => {
            view.draw_list(canvas, ui, hover);
            let scroll = scroll_of(view, window);
            let touch = hover.touch(Target::ScrollBar);
            scroll.draw(canvas, ui, scroll_bar(window), touch);
        }
        _ => canvas.fill(window, scheme.surface),
    }
    match view.map(|view| &view.problem) {
        None if tab.loading.is_none() => ui.empty(
            canvas,
            area,
            Icon::GLOBE,
            "Where to?",
            "Type an address above, or words to search for.",
        ),
        Some(Some(problem)) => {
            ui.empty(canvas, area, Icon::GLOBE, "This page did not open", problem);
        }
        _ => {}
    }
    draw_target(canvas, ui, view, hover);
    canvas.fill(Area::new(0, 0, window.width, TOP), scheme.surface);
    draw_bar(canvas, ui, tab, hover);
}

/// Draws the part of a page that is in an area of the window.
pub fn draw_page(pixels: &mut [u32], size: (i32, i32), view: &mut View, area: Area) {
    let page = page_area(Area::new(0, 0, size.0, size.1));
    let mut surface = Surface::new(pixels, size.0, size.1, page);
    surface.shift = -view.scroll;
    // The page draws its things, and asks itself for what is in them.
    let list = core::mem::take(&mut view.list);
    surface.page(&list, view, area);
    view.list = list;
}

/// Says where a link goes, before someone clicks it.
fn draw_target(canvas: &mut Canvas, ui: &Ui, view: Option<&View>, hover: &Hover<Target>) {
    let (Some(view), Some(Target::Link(link))) = (view, hover.over()) else {
        return;
    };
    let window = canvas.area();
    let Some(address) = view.link(link) else {
        return;
    };
    let text = address.to_string();
    let width = text::width(Style::SMALL, &text) + 24;
    let width = width.min(window.width * 3 / 4);
    let area = Area::new(8, window.height - 34, width, 26);
    canvas.round(area, 13, ui.scheme.container_highest, 256);
    let place = Area::new(area.x + 12, area.y, area.width - 22, area.height);
    canvas.write_left(place, Style::SMALL, &text, ui.scheme.on_surface);
}

fn draw_bar(canvas: &mut Canvas, ui: &Ui, tab: &Tab, hover: &Hover<Target>) {
    let scheme = &ui.scheme;
    let window = canvas.area();
    let can_go = tab.can_go();
    let again = if tab.loading.is_some() {
        Icon::CLOSE
    } else {
        Icon::RESTART_ALT
    };
    let buttons = [
        (Target::Back, Icon::ARROW_BACK, can_go.0),
        (Target::Forward, Icon::ARROW_FORWARD, can_go.1),
        (Target::Reload, again, tab.address().is_some()),
    ];
    for (target, icon, is_on) in buttons {
        let mut button = IconButton::new(icon);
        button.is_off = !is_on;
        button.touch = hover.touch(target);
        button.draw(canvas, ui, button_area(target));
    }
    let area = field_area(window);
    if tab.is_typing && !tab.is_all_chosen {
        tab.field.draw_in(canvas, ui, area, true);
    } else {
        let touch = hover.touch(Target::Field);
        let color = ui.touched(scheme.container_highest, scheme.on_surface, touch);
        canvas.round(area, 16, color, 256);
        if tab.is_typing {
            canvas.round_line(area, 16, 2, scheme.primary, 256);
        }
        if let Some(address) = tab.address() {
            if !tab.is_typing && hover.touch(Target::Site) != Touch::None {
                let site = site_area(window, address);
                canvas.round(site, site.height / 2, scheme.on_surface, 28);
            }
            draw_address(canvas, ui, area, address, tab.is_all_chosen);
        } else {
            let place = Area::new(area.x + 16, area.y, area.width - 32, area.height);
            let color = scheme.on_surface_quiet;
            canvas.write_left(place, Style::BODY, "Search or type an address", color);
        }
    }
    if let Some(loading) = &tab.loading {
        let passed = uno::uptime().saturating_sub(loading.since);
        // It goes from left to right again and again, as nobody knows how long
        // this takes.
        let width = window.width / 4;
        let along = (passed % 1400) as i32 * (window.width + width) / 1400 - width;
        canvas.round(Area::new(along, TOP - 3, width, 3), 1, scheme.primary, 256);
    }
}

/// An address with letters of all languages instead of "%D7%A9". What has a meaning in
/// addresses, or cannot be seen, stays as it is.
fn readable(address: &str) -> String {
    let mut text = String::from(LEFT_TO_RIGHT);
    let mut rest = address;
    while let Some(place) = rest.find('%') {
        text.push_str(&rest[..place]);
        rest = &rest[place..];
        let digits = rest.split('%').skip(1).map_while(|part| {
            let digits = part.get(..2)?;
            let byte = u8::from_str_radix(digits, 16).ok()?;
            Some((byte, part.len() > 2))
        });
        let mut bytes = Vec::new();
        for (byte, is_last) in digits {
            bytes.push(byte);
            if is_last {
                break;
            }
        }
        let letters = bytes.utf8_chunks().next().map_or("", |chunk| chunk.valid());
        let is_letter = |c: &char| !c.is_ascii() && (c.is_alphanumeric() || text::is_mark(*c));
        let length: usize = letters
            .chars()
            .take_while(is_letter)
            .map(char::len_utf8)
            .sum();
        let shown = (3 * length).max(1);
        text.push_str(if length > 0 { &letters[..length] } else { "%" });
        rest = &rest[shown..];
    }
    text.push_str(rest);
    text
}

fn draw_address(canvas: &mut Canvas, ui: &Ui, area: Area, address: &Address, is_chosen: bool) {
    let scheme = &ui.scheme;
    let line = Style::BODY.line_height();
    let y = area.y + (area.height - line) / 2;
    let end = area.right() - 14;
    if is_chosen {
        let text = address.to_string();
        let width = text::width(Style::BODY, &text).min(end - area.x - 16);
        let back = Area::new(area.x + 13, y - 2, width + 6, line + 4);
        canvas.round(back, 4, scheme.primary_container, 256);
        let place = Area::new(area.x + 16, area.y, width, area.height);
        let color = scheme.on_primary_container;
        canvas.write_left(place, Style::BODY, &text, color);
        return;
    }
    let mut x = area.x + 14;
    if address.is_secure {
        let place = Area::new(x, area.y, 18, area.height);
        canvas.icon(place, 18, Icon::LOCK, scheme.on_surface_quiet);
        x += 26;
    } else {
        x = canvas.write(x + 2, y, Style::BODY, NOT_SECURE, scheme.error) + 10;
    }
    // Who the page is from matters most, so nothing can hide it.
    let host = address.host_and_port();
    let place = Area::new(x, area.y, end - x, area.height);
    canvas.write_left(place, Style::BODY, &host, scheme.on_surface);
    x += text::width(Style::BODY, &host);
    let rest = match address.part.as_str() {
        "" => address.path.clone(),
        part => format!("{}#{part}", address.path),
    };
    if rest != "/" && x + 20 < end {
        let place = Area::new(x, area.y, end - x, area.height);
        canvas.write_left(
            place,
            Style::BODY,
            &readable(&rest),
            scheme.on_surface_quiet,
        );
    }
}
