//! The strip with the tabs, and the groups that they can be in.

use super::draw::{BAR, TABS};
use super::tab::Tab;
use crate::Target;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};
use uno::widgets::{Hover, IconButton, Touch, Ui};

const EDGE: i32 = 10;
const TOP: i32 = 6;
const HEIGHT: i32 = TABS - TOP;
const GAP: i32 = 4;
/// A tab is never wider or narrower than this.
const WIDEST: i32 = 220;
const NARROWEST: i32 = 44;
/// Narrower ones have no button to close them.
const WITH_BUTTON: i32 = 84;
const NEW: i32 = 36;
/// The longest that the name of a group can be here.
const NAME: i32 = 150;
/// How many colors groups can have.
pub const COLORS: usize = uno::color::ACCENTS;

/// Tabs that belong together.
pub struct Group {
    pub id: u32,
    pub name: String,
    /// The number of an accent color.
    pub color: usize,
    /// Its tabs are hidden.
    pub is_folded: bool,
}

/// Something on the strip.
pub struct Place {
    pub target: Target,
    pub area: Area,
}

/// What a group is called on the strip.
fn label(group: &Group, tabs: &[Tab]) -> String {
    let count = tabs
        .iter()
        .filter(|tab| tab.group == Some(group.id))
        .count();
    match (group.name.as_str(), group.is_folded) {
        (name, false) => name.into(),
        ("", true) => format!("{count}"),
        (name, true) => format!("{name}  {count}"),
    }
}

/// The groups at the front of their first tabs, and the tabs that are not hidden.
fn parts<'a>(tabs: &'a [Tab], groups: &'a [Group]) -> Vec<(Option<&'a Group>, Option<&'a Tab>)> {
    let mut parts = Vec::new();
    let mut last = None;
    for tab in tabs {
        let group = groups.iter().find(|group| tab.group == Some(group.id));
        if let Some(group) = group.filter(|group| last != Some(group.id)) {
            parts.push((Some(group), None));
        }
        last = tab.group;
        if group.is_none_or(|group| !group.is_folded) {
            parts.push((group, Some(tab)));
        }
    }
    parts
}

/// The part of the strip that the tabs can use.
fn room(width: i32) -> Area {
    Area::new(EDGE, TOP, (width - 2 * EDGE - NEW - GAP).max(0), HEIGHT)
}

/// Everything on the strip from left to right. If it does not all fit, the tab
/// that is open is there anyway.
pub fn places(tabs: &[Tab], groups: &[Group], now: u32, width: i32) -> Vec<Place> {
    let parts = parts(tabs, groups);
    let room = room(width);
    let chip = |group: &Group| {
        let name = text::width(Style::SMALL, &label(group, tabs)).min(NAME);
        if name == 0 { 18 } else { name + 20 }
    };
    let chips: i32 = parts
        .iter()
        .filter(|(_, tab)| tab.is_none())
        .map(|(group, _)| group.map_or(0, chip) + GAP)
        .sum();
    let count = parts.iter().filter(|(_, tab)| tab.is_some()).count() as i32;
    let size = (room.width - chips) / count.max(1) - GAP;
    let size = size.clamp(NARROWEST, WIDEST);
    let mut places = Vec::new();
    let mut x = room.x;
    for (group, tab) in parts {
        let (target, width) = match (group, tab) {
            (_, Some(tab)) => (Target::Tab(tab.id), size),
            (Some(group), None) => (Target::Group(group.id), chip(group)),
            _ => continue,
        };
        let area = Area::new(x, TOP, width, HEIGHT);
        places.push(Place { target, area });
        x += width + GAP;
    }
    let too_much = x - GAP - room.right();
    let open = places.iter().find(|place| place.target == Target::Tab(now));
    if let Some(open) = open.filter(|_| too_much > 0) {
        let middle = open.area.x + size / 2 - room.x - room.width / 2;
        let shift = middle.clamp(0, too_much);
        for place in &mut places {
            place.area.x -= shift;
        }
        x -= shift;
    }
    let area = Area::new(x.min(room.right() + GAP), TOP, NEW, HEIGHT);
    let target = Target::NewTab;
    places.push(Place { target, area });
    places
}

/// The button that closes a tab.
fn close_area(tab: Area) -> Option<Area> {
    (tab.width >= WITH_BUTTON).then(|| Area::new(tab.right() - 32, tab.y + 4, 28, HEIGHT - 8))
}

pub fn target_at(places: &[Place], width: i32, x: i32, y: i32) -> Option<Target> {
    let found = places.iter().find(|place| {
        let is_seen = place.target == Target::NewTab || x < room(width).right();
        is_seen && place.area.contains(x, y)
    })?;
    Some(match found.target {
        Target::Tab(id) if close_area(found.area).is_some_and(|area| area.contains(x, y)) => {
            Target::CloseTab(id)
        }
        target => target,
    })
}

pub fn draw(
    canvas: &mut Canvas,
    ui: &Ui,
    tabs: &[Tab],
    groups: &[Group],
    now: u32,
    hover: &Hover<Target>,
) {
    let scheme = &ui.scheme;
    let width = canvas.area().width;
    canvas.fill(Area::new(0, 0, width, TABS), scheme.surface);
    let places = places(tabs, groups, now, width);
    let clip = canvas.clip;
    let mut before = None;
    for place in &places {
        let area = place.area;
        let room = room(width);
        canvas.clip = match place.target {
            Target::NewTab => clip,
            _ => clip.overlap(&Area::new(room.x, 0, room.width, TABS + BAR)),
        };
        match place.target {
            Target::Tab(id) => {
                let Some(tab) = tabs.iter().find(|tab| tab.id == id) else {
                    continue;
                };
                let group = groups.iter().find(|group| tab.group == Some(group.id));
                let color = group.map(|group| scheme.accent(group.color).0);
                // A thin line between two that are both not open.
                if before.is_some_and(|before| before != now) && id != now {
                    let line = Area::new(area.x - GAP / 2 - 1, area.y + 10, 1, HEIGHT - 20);
                    canvas.shade(line, scheme.outline, 160);
                }
                draw_tab(canvas, ui, tab, area, id == now, color, hover);
                before = Some(id);
            }
            Target::Group(id) => {
                before = None;
                let Some(group) = groups.iter().find(|group| group.id == id) else {
                    continue;
                };
                let (back, front) = scheme.accent(group.color);
                let back = ui.touched(back, front, hover.touch(place.target));
                let chip = Area::new(area.x, area.y + 6, area.width, HEIGHT - 12);
                let chip = if area.width == 18 {
                    Area::new(area.x + 1, area.y + 10, 16, 16)
                } else {
                    chip
                };
                canvas.round(chip, 9, back, 256);
                let name = Area::new(chip.x + 10, chip.y, chip.width - 18, chip.height);
                canvas.write_left(name, Style::SMALL, &label(group, tabs), front);
            }
            target => {
                let mut button = IconButton::new(Icon::ADD);
                button.touch = hover.touch(target);
                button.draw(canvas, ui, area);
            }
        }
    }
    canvas.clip = clip;
}

fn draw_tab(
    canvas: &mut Canvas,
    ui: &Ui,
    tab: &Tab,
    area: Area,
    is_open: bool,
    group: Option<u32>,
    hover: &Hover<Target>,
) {
    let scheme = &ui.scheme;
    let touch = match hover.touch(Target::Tab(tab.id)) {
        Touch::None => hover.touch(Target::CloseTab(tab.id)),
        touch => touch,
    };
    if is_open {
        canvas.round(area, 12, scheme.container_highest, 256);
    } else if touch != Touch::None {
        canvas.round(area, 12, scheme.on_surface, 20);
    }
    if let Some(color) = group {
        let line = Area::new(area.x + 10, area.bottom() - 3, area.width - 20, 3);
        canvas.round(line, 1, color, 256);
    }
    let sign = Area::new(area.x + 12, area.y + (HEIGHT - 20) / 2, 20, 20);
    if let Some(loading) = &tab.loading {
        draw_waiting(canvas, sign, scheme.primary, loading.since);
    } else {
        draw_sign(canvas, ui, tab, sign);
    }
    let close = close_area(area);
    let end = close.map_or(area.right() - 6, |close| close.x - 2);
    let color = if is_open {
        scheme.on_surface
    } else {
        scheme.on_surface_quiet
    };
    let room = Area::new(sign.right() + 8, area.y, end - sign.right() - 8, HEIGHT);
    if room.width > 14 {
        canvas.write_left(room, Style::SMALL, tab.title(), color);
    }
    if let Some(close) = close.filter(|_| is_open || touch != Touch::None) {
        let mut button = IconButton::new(Icon::CLOSE);
        button.touch = hover.touch(Target::CloseTab(tab.id));
        button.draw(canvas, ui, close);
    }
}

/// The first letter of the site, as a sign for it. Tabs that play something have another.
fn draw_sign(canvas: &mut Canvas, ui: &Ui, tab: &Tab, area: Area) {
    let scheme = &ui.scheme;
    if tab
        .view
        .as_ref()
        .is_some_and(|view| view.sounds.is_playing())
    {
        canvas.icon(area, 18, Icon::VOLUME_UP_FILL, scheme.primary);
        return;
    }
    let host = tab.view.as_ref().map_or("", |view| &view.address.host);
    let name = host.strip_prefix("www.").unwrap_or(host);
    let Some(letter) = name.chars().next().filter(|c| c.is_ascii_alphanumeric()) else {
        canvas.icon(area, 18, Icon::GLOBE, scheme.on_surface_quiet);
        return;
    };
    // The same site always has the same color.
    let number = name
        .bytes()
        .fold(0, |sum, byte| sum * 31 % 9973 + usize::from(byte));
    let (back, front) = scheme.accent(number);
    canvas.round(area, 6, back, 256);
    let letter = letter.to_ascii_uppercase();
    let letter = letter.encode_utf8(&mut [0; 4]).as_bytes().to_vec();
    let letter = str::from_utf8(&letter).unwrap_or("");
    let wide = text::width(Style::SMALL, letter);
    let place = Area::new(area.x + (area.width - wide + 1) / 2, area.y, wide + 2, 20);
    canvas.write_left(place, Style::SMALL, letter, front);
}

/// Dots that go around while a page loads.
fn draw_waiting(canvas: &mut Canvas, area: Area, color: u32, since: u64) {
    const RING: [(i32, i32); 8] = [
        (0, -7),
        (5, -5),
        (7, 0),
        (5, 5),
        (0, 7),
        (-5, 5),
        (-7, 0),
        (-5, -5),
    ];
    let first = (uno::uptime().saturating_sub(since) / 90) as usize;
    for (place, (x, y)) in RING.into_iter().enumerate() {
        // The newest one is the brightest.
        let age = (first + RING.len() - place) % RING.len();
        let alpha = 256 - 28 * age as u32;
        let middle = (area.x + area.width / 2, area.y + area.height / 2);
        canvas.circle(middle.0 + x, middle.1 + y, 2, color, alpha);
    }
}
