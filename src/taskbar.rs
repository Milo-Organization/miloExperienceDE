//! The taskbar: a bar of glass that floats just above the bottom edge, almost as
//! wide as the screen. From the left: the milo button, the
//! pinned apps and the other open apps. At the right end: a small dock with
//! every app that runs, and the time.

use crate::apps;
use crate::choices::Choices;
use crate::window::Window;
use alloc::vec::Vec;
use uno::drawing::Area;
use uno::motion::Spring;

#[path = "taskbar/draw.rs"]
mod draw;

pub use draw::{View, draw, label};

pub const HEIGHT: i32 = 52;
/// The wallpaper shows this far to its left, right and below it, and enlarged
/// windows end this far above it.
pub const GAP: i32 = 8;
pub const RADIUS: i32 = 14;

/// Where the taskbar is. Panels line up with it.
pub fn area(screen: (i32, i32)) -> Area {
    Area::new(GAP, screen.1 - HEIGHT - GAP, screen.0 - 2 * GAP, HEIGHT)
}
/// The place of one app, and its icon in it.
const PLACE: i32 = 48;
const ICON: i32 = 36;
/// The places in the dock at the right end, and its padding.
const TRAY_PLACE: i32 = 30;
const TRAY_PADDING: i32 = 6;
const CLOCK: i32 = 84;
/// How long the pointer rests before the name of an app shows.
const LABEL_AFTER: u64 = 350;

/// What in the taskbar the pointer can be on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Milo,
    /// An app among the big icons.
    App(usize),
    /// An app in the dock at the right.
    Tray(usize),
    Clock,
}

/// Where everything is.
pub struct Layout {
    pub bar: Area,
    pub milo: Area,
    /// The app and its place.
    pub items: Vec<(usize, Area)>,
    /// The line between pinned apps and the others.
    pub line: Option<Area>,
    pub tray: Area,
    pub tray_items: Vec<(usize, Area)>,
    /// How many running apps have no room in the dock.
    pub more: usize,
    pub clock: Area,
}

/// The pinned apps, in their order.
fn pinned(choices: &Choices) -> Vec<usize> {
    let mut list: Vec<usize> = Vec::new();
    for name in &choices.pinned {
        let found = apps::ALL
            .iter()
            .position(|app| app.name.eq_ignore_ascii_case(name));
        if let Some(found) = found.filter(|found| !list.contains(found)) {
            list.push(found);
        }
    }
    list
}

pub fn layout(screen: (i32, i32), choices: &Choices, running: &[usize]) -> Layout {
    let bar = area(screen);
    let milo = Area::new(bar.x, bar.y, PLACE + 8, HEIGHT);
    let clock = Area::new(bar.right() - CLOCK - 4, bar.y, CLOCK + 4, HEIGHT);

    // The dock takes at most a third of the bar.
    let fits = ((bar.width / 3 - 2 * TRAY_PADDING) / TRAY_PLACE).max(1) as usize;
    let shown = running.len().min(fits);
    let more = running.len() - shown;
    let width = if running.is_empty() {
        0
    } else {
        shown as i32 * TRAY_PLACE + 2 * TRAY_PADDING + i32::from(more > 0) * TRAY_PLACE
    };
    let tray = Area::new(clock.x - width - 8, bar.y + 8, width, HEIGHT - 16);
    let tray_items = running
        .iter()
        .take(shown)
        .enumerate()
        .map(|(i, &app)| {
            let x = tray.x + TRAY_PADDING + i as i32 * TRAY_PLACE;
            (app, Area::new(x, tray.y, TRAY_PLACE, tray.height))
        })
        .collect();

    let mut list = pinned(choices);
    let pinned_count = list.len();
    for &app in running {
        if !list.contains(&app) {
            list.push(app);
        }
    }
    let has_line = list.len() > pinned_count && pinned_count > 0;
    let start = milo.right() + 4;
    let room = tray.x - 8 - start - if has_line { 12 } else { 0 };
    let place = (room / list.len().max(1) as i32).clamp(24, PLACE);
    let mut line = None;
    let mut x = start;
    let items = list
        .iter()
        .enumerate()
        .map(|(i, &app)| {
            if has_line && i == pinned_count {
                line = Some(Area::new(x + 5, bar.y + 14, 2, HEIGHT - 28));
                x += 12;
            }
            let area = Area::new(x, bar.y, place, HEIGHT);
            x += place;
            (app, area)
        })
        .collect();
    Layout {
        bar,
        milo,
        items,
        line,
        tray,
        tray_items,
        more,
        clock,
    }
}

impl Layout {
    /// Whether a place belongs to the taskbar. The gaps beside and below it
    /// do, so that the pointer can be thrown into a corner.
    pub fn covers(&self, x: i32, y: i32) -> bool {
        y >= self.bar.y && x >= 0 && y < self.bar.bottom() + GAP && x < self.bar.right() + GAP
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        if !self.covers(x, y) {
            return None;
        }
        // The gap counts as part of the nearest button.
        let x = x.clamp(self.bar.x, self.bar.right() - 1);
        let y = y.min(self.bar.bottom() - 1);
        if self.milo.contains(x, y) {
            return Some(Hit::Milo);
        }
        if self.clock.contains(x, y) {
            return Some(Hit::Clock);
        }
        let find = |list: &[(usize, Area)]| {
            list.iter()
                .find(|(_, area)| area.contains(x, y))
                .map(|&(app, _)| app)
        };
        if let Some(app) = find(&self.items) {
            return Some(Hit::App(app));
        }
        find(&self.tray_items).map(Hit::Tray)
    }

    /// The icon of an app, for windows that go there.
    pub fn icon_of(&self, app: usize) -> Area {
        let found = self.items.iter().find(|(other, _)| *other == app);
        let place = found.map_or(self.milo, |&(_, area)| area);
        Area::new(
            place.x + (place.width - ICON) / 2,
            place.y + (place.height - ICON) / 2,
            ICON,
            ICON,
        )
    }
}

/// What moves in the taskbar.
pub struct Taskbar {
    /// The order in which apps were opened.
    pub running: Vec<usize>,
    pub hover: Option<Hit>,
    hover_since: u64,
    pub is_down: bool,
    /// The middle of the pill behind the active app.
    pill: Spring,
    /// How much it shows, 0..=256.
    pill_alpha: Spring,
    /// How much bigger the icon under the pointer is, in 1/16 pixels.
    grow: Spring,
    /// The milo shape turns when the launcher is open, in 1/4096 of a turn.
    pub turn: Spring,
    pub label_shown: bool,
}

impl Taskbar {
    pub fn new() -> Self {
        Self {
            running: Vec::new(),
            hover: None,
            hover_since: 0,
            is_down: false,
            pill: Spring::new(0, 60, 360),
            pill_alpha: Spring::new(0, 100, 1200),
            grow: Spring::new(0, 45, 600),
            turn: Spring::new(0, 75, 420),
            label_shown: false,
        }
    }

    /// Keeps the order of apps: new ones go to the end.
    pub fn set_running(&mut self, windows: &[Window]) {
        let has = |app: usize| {
            windows
                .iter()
                .any(|window| window.app == app && window.memory.is_some())
        };
        self.running.retain(|&app| has(app));
        let mut new: Vec<&Window> = windows.iter().filter(|w| w.memory.is_some()).collect();
        new.sort_by_key(|window| window.id);
        for window in new {
            if !self.running.contains(&window.app) {
                self.running.push(window.app);
            }
        }
    }

    /// Returns whether something changed.
    pub fn point(&mut self, hit: Option<Hit>, is_down: bool, now: u64) -> bool {
        if hit == self.hover && is_down == self.is_down {
            return false;
        }
        if hit != self.hover {
            self.hover = hit;
            self.hover_since = now;
            self.label_shown = false;
            self.grow.jump_to(0);
        }
        self.is_down = is_down;
        // Pressing squeezes, and letting go bounces back.
        self.grow.go_to(match (hit, is_down) {
            (None, _) => 0,
            (_, true) => -4 * 16,
            _ => 4 * 16,
        });
        true
    }

    /// How much bigger than at rest an icon is, in pixels.
    pub fn growth(&self, hit: Hit) -> i32 {
        if self.hover == Some(hit) {
            self.grow.value() / 16
        } else {
            0
        }
    }

    pub fn follow(&mut self, layout: &Layout, active: Option<usize>) {
        let found = active.and_then(|app| {
            layout
                .items
                .iter()
                .find(|(other, _)| *other == app)
                .copied()
        });
        match found {
            Some((_, area)) => {
                let middle = area.x + area.width / 2;
                if self.pill_alpha.value() == 0 {
                    self.pill.jump_to(middle);
                } else {
                    self.pill.go_to(middle);
                }
                self.pill_alpha.go_to(256);
            }
            None => self.pill_alpha.go_to(0),
        }
    }

    /// The pill: its middle, how much it stretches and how much it shows.
    pub fn pill(&self) -> (i32, i32, u32) {
        let stretch = (self.pill.speed().abs() / 50).min(28);
        (
            self.pill.value(),
            stretch,
            self.pill_alpha.value().clamp(0, 256) as u32,
        )
    }

    /// Returns whether something moves or the label appears now.
    pub fn step(&mut self, milliseconds: u32, now: u64) -> bool {
        let mut moves = self.pill.step(milliseconds);
        moves |= self.pill_alpha.step(milliseconds);
        moves |= self.grow.step(milliseconds);
        moves |= self.turn.step(milliseconds);
        let wants = matches!(self.hover, Some(Hit::App(_) | Hit::Tray(_))) && !self.is_down;
        if wants && !self.label_shown && now >= self.hover_since + LABEL_AFTER {
            self.label_shown = true;
            moves = true;
        }
        moves
    }

    /// When the label will appear, if it is waiting.
    pub fn wakes_at(&self) -> Option<u64> {
        let wants = matches!(self.hover, Some(Hit::App(_) | Hit::Tray(_))) && !self.label_shown;
        wants.then(|| self.hover_since + LABEL_AFTER)
    }
}
