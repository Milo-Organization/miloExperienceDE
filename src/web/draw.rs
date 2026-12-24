//! Draws the window: the page, and the bar with the address above it.

use super::Target;
use super::address::Address;
use super::layout::{Content, Piece};
use super::view::{State, View};
use alloc::format;
use alloc::string::ToString;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};
use uno::widgets::{Hover, IconButton, Scroll, TextField, Touch, Ui};

/// The height of the bar at the top.
pub const BAR: i32 = 60;
const BUTTON: i32 = 40;
const RADIUS: i32 = 12;

/// Everything in the bar, for drawing it.
pub struct Bar<'a> {
    pub field: &'a TextField,
    pub is_typing: bool,
    /// The next character replaces the whole address.
    pub is_all_chosen: bool,
    pub can_go: (bool, bool),
    /// The address that is loading, and for how long, in milliseconds.
    pub loading: Option<(&'a Address, u64)>,
}

pub fn page_area(window: Area) -> Area {
    Area::new(0, BAR, window.width, (window.height - BAR).max(0))
}

pub fn scroll_bar(window: Area) -> Area {
    Area::new(
        window.width - 14,
        BAR + 4,
        12,
        (window.height - BAR - 8).max(0),
    )
}

pub fn scroll_of(view: &View, window: Area) -> Scroll {
    Scroll {
        total: view.layout.height.max(0) as usize,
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
        (BAR - BUTTON) / 2,
        BUTTON,
        BUTTON,
    )
}

pub fn field_area(window: Area) -> Area {
    let x = button_area(Target::Reload).right() + 8;
    Area::new(
        x,
        (BAR - BUTTON) / 2,
        (window.width - x - 14).max(0),
        BUTTON,
    )
}

pub fn draw(canvas: &mut Canvas, ui: &Ui, view: Option<&View>, hover: &Hover<Target>, bar: &Bar) {
    let window = canvas.area();
    let scheme = &ui.scheme;
    canvas.fill(window, scheme.surface);
    let area = page_area(window);
    match view {
        None if bar.loading.is_none() => ui.empty(
            canvas,
            area,
            Icon::GLOBE,
            "Where to?",
            "Type an address above, or words to search for.",
        ),
        None => {}
        Some(view) => match &view.problem {
            Some(problem) => {
                ui.empty(canvas, area, Icon::GLOBE, "This page did not open", problem);
            }
            None => {
                draw_page(canvas, ui, view, hover);
                view.draw_list(canvas, ui, hover);
                let scroll = scroll_of(view, window);
                scroll.draw(
                    canvas,
                    ui,
                    scroll_bar(window),
                    hover.touch(Target::ScrollBar),
                );
            }
        },
    }
    draw_target(canvas, ui, view, hover);
    // The page went under the bar.
    canvas.fill(Area::new(0, 0, window.width, BAR), scheme.surface);
    draw_bar(canvas, ui, view, hover, bar);
}

fn draw_page(canvas: &mut Canvas, ui: &Ui, view: &View, hover: &Hover<Target>) {
    let window = page_area(canvas.area());
    for piece in &view.layout.pieces {
        let area = piece.area.moved(0, BAR - view.scroll);
        // Letters can reach a bit out of their line.
        if area.bottom() < window.y - 8 || area.y > window.bottom() + 8 {
            continue;
        }
        let touch = piece
            .link
            .map_or(Touch::None, |link| hover.touch(Target::Link(link)));
        if let Content::Field(place) = piece.content {
            view.draw_field(canvas, ui, place, area, hover);
        } else {
            draw_piece(canvas, ui, view, piece, area, touch);
        }
    }
}

fn draw_piece(canvas: &mut Canvas, ui: &Ui, view: &View, piece: &Piece, area: Area, touch: Touch) {
    let scheme = &ui.scheme;
    match &piece.content {
        Content::Field(_) => {}
        Content::Rule => canvas.fill(area, scheme.container_highest),
        Content::Back => canvas.round(area, RADIUS, scheme.container, 256),
        Content::Text { text, style } => {
            let is_link = piece.link.is_some();
            let color = if is_link {
                scheme.primary
            } else {
                scheme.on_surface
            };
            let y = area.y + (area.height - style.line_height()) / 2;
            canvas.write(area.x, y, *style, text, color);
            if is_link && touch != Touch::None {
                let line = Area::new(area.x, y + style.ascent() + 2, area.width, 1);
                canvas.fill(line, color);
            }
        }
        &Content::Picture(place) => {
            let slot = &view.slots[place];
            if area.is_empty() {
                return;
            }
            if let State::Ready(picture) = &slot.state {
                let picture = slot.fitted.as_ref().unwrap_or(picture);
                if picture.pixels.len() >= area.width as usize * area.height as usize {
                    let stride = area.width as usize;
                    let radius = RADIUS.min(area.height / 8);
                    canvas.copy_round(area, radius, &picture.pixels, stride, 256);
                }
                if touch != Touch::None {
                    canvas.round_line(area, RADIUS, 2, scheme.primary, 256);
                }
                return;
            }
            canvas.round(area, RADIUS, scheme.container, 256);
            let color = scheme.on_surface_quiet;
            let line = area.y + (area.height - 24) / 2;
            canvas.icon(Area::new(area.x + 12, line, 20, 24), 20, Icon::IMAGE, color);
            let room = Area::new(area.x + 42, line, area.width - 54, 24);
            let text = &view.page.pictures[place].text;
            canvas.write_left(room, Style::LABEL, text, color);
        }
    }
}

/// Says where a link goes, before someone clicks it.
fn draw_target(canvas: &mut Canvas, ui: &Ui, view: Option<&View>, hover: &Hover<Target>) {
    let (Some(view), Some(Target::Link(link))) = (view, hover.over()) else {
        return;
    };
    let window = canvas.area();
    let text = view.page.links[link].to_string();
    let width = text::width(Style::SMALL, &text) + 24;
    let width = width.min(window.width * 3 / 4);
    let area = Area::new(8, window.height - 34, width, 26);
    canvas.round(area, 13, ui.scheme.container_highest, 256);
    let place = Area::new(area.x + 12, area.y, area.width - 22, area.height);
    canvas.write_left(place, Style::SMALL, &text, ui.scheme.on_surface);
}

fn draw_bar(canvas: &mut Canvas, ui: &Ui, view: Option<&View>, hover: &Hover<Target>, bar: &Bar) {
    let scheme = &ui.scheme;
    let window = canvas.area();
    let again = if bar.loading.is_some() {
        Icon::CLOSE
    } else {
        Icon::RESTART_ALT
    };
    let buttons = [
        (Target::Back, Icon::ARROW_BACK, bar.can_go.0),
        (Target::Forward, Icon::ARROW_FORWARD, bar.can_go.1),
        (
            Target::Reload,
            again,
            view.is_some() || bar.loading.is_some(),
        ),
    ];
    for (target, icon, is_on) in buttons {
        let mut button = IconButton::new(icon);
        button.is_off = !is_on;
        button.touch = hover.touch(target);
        button.draw(canvas, ui, button_area(target));
    }
    let area = field_area(window);
    if bar.is_typing && !bar.is_all_chosen {
        bar.field.draw_in(canvas, ui, area, true);
    } else {
        let touch = hover.touch(Target::Field);
        let color = ui.touched(scheme.container_highest, scheme.on_surface, touch);
        canvas.round(area, 16, color, 256);
        if bar.is_typing {
            canvas.round_line(area, 16, 2, scheme.primary, 256);
        }
        let address = match bar.loading {
            Some((address, _)) => Some(address),
            None => view.map(|view| &view.address),
        };
        if let Some(address) = address {
            draw_address(canvas, ui, area, address, bar.is_all_chosen);
        } else {
            let place = Area::new(area.x + 16, area.y, area.width - 32, area.height);
            let color = scheme.on_surface_quiet;
            canvas.write_left(place, Style::BODY, "Search or type an address", color);
        }
    }
    if let Some((_, passed)) = bar.loading {
        // It goes from left to right again and again, as nobody knows how long
        // this takes.
        let width = window.width / 4;
        let along = (passed % 1400) as i32 * (window.width + width) / 1400 - width;
        canvas.round(Area::new(along, BAR - 3, width, 3), 1, scheme.primary, 256);
    }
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
        x = canvas.write(x + 2, y, Style::BODY, "Not secure", scheme.error) + 10;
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
        canvas.write_left(place, Style::BODY, &rest, scheme.on_surface_quiet);
    }
}
