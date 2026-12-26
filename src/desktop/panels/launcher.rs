//! The launcher: a search field, the apps in five columns, and the way to the
//! style, the settings and the power menu.

use crate::panels::apps::{self, App};
use crate::panels::controls::{self, Paint, Touches};
use crate::panels::panel::{Around, Kind, Order, Panel};
use alloc::string::String;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::keys;
use uno::motion::Spring;
use uno::screen::KeyEvent;
use uno::shapes::Shape;
use uno::text::{self, Style};

const WIDTH: i32 = 560;
const PADDING: i32 = 24;
const SEARCH_HEIGHT: i32 = 52;
const COLUMNS: usize = 5;
const CELL_HEIGHT: i32 = 112;
const CELL_WIDTH: i32 = (WIDTH - 2 * PADDING) / COLUMNS as i32;
const ROW_HEIGHT: i32 = 44;
/// What is there when nothing matches.
const EMPTY_HEIGHT: i32 = 184;
/// Everything apart from the apps.
const FRAME: i32 = PADDING + SEARCH_HEIGHT + 16 + 12 + ROW_HEIGHT + 20;
/// Longer searches than this find nothing anyway.
const LONGEST: usize = 64;

/// The three buttons at the bottom come after the apps.
const STYLE: usize = apps::ALL.len();
const SETTINGS: usize = STYLE + 1;
const POWER: usize = STYLE + 2;
const COUNT: usize = POWER + 1;

pub struct Launcher {
    query: String,
    /// The one among the matches that Enter starts.
    chosen: usize,
    /// The first row that is shown, if they do not all fit.
    first_row: usize,
    touches: Touches,
    height: Option<Spring>,
}

impl Default for Launcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Launcher {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            chosen: 0,
            first_row: 0,
            touches: Touches::default(),
            height: None,
        }
    }

    /// The places in `apps::ALL` that the search finds. Names that start with it
    /// come first.
    fn matches(&self) -> Vec<usize> {
        let wanted = self.query.trim().to_lowercase();
        let mut starts = Vec::new();
        let mut holds = Vec::new();
        for (place, app) in apps::ALL.iter().enumerate() {
            let name = app.name.to_lowercase();
            if name.starts_with(&wanted) {
                starts.push(place);
            } else if name.contains(&wanted) {
                holds.push(place);
            }
        }
        starts.append(&mut holds);
        starts
    }

    /// How many rows there are, and how many of them fit on the screen.
    fn rows(&self, around: &Around) -> (usize, usize) {
        let rows = self.matches().len().div_ceil(COLUMNS);
        let outside = controls::below_bar();
        let free = controls::above_taskbar(around.screen.1) - outside;
        let room = (free - FRAME) / CELL_HEIGHT;
        (rows, rows.min(room.max(1) as usize))
    }

    fn full_height(&self, around: &Around) -> i32 {
        let (_, shown) = self.rows(around);
        let apps = if shown == 0 {
            EMPTY_HEIGHT
        } else {
            shown as i32 * CELL_HEIGHT
        };
        FRAME + apps
    }

    fn grid(area: Area) -> Area {
        let top = PADDING + SEARCH_HEIGHT + 16;
        Area::new(
            area.x + PADDING,
            area.y + top,
            area.width - 2 * PADDING,
            (area.height - FRAME).max(0),
        )
    }

    /// Where a match is, counted from the first one. Few matches stand from the
    /// left, like the others.
    fn cell(&self, area: Area, at: usize) -> Area {
        let grid = Self::grid(area);
        let row = (at / COLUMNS) as i32 - self.first_row as i32;
        Area::new(
            grid.x + (at % COLUMNS) as i32 * CELL_WIDTH,
            grid.y + row * CELL_HEIGHT,
            CELL_WIDTH,
            CELL_HEIGHT,
        )
    }

    fn button(area: Area, which: usize) -> Area {
        let from_right = (POWER - which) as i32;
        Area::new(
            area.right() - PADDING - 40 - from_right * 48,
            area.bottom() - 20 - ROW_HEIGHT + 2,
            40,
            40,
        )
    }

    /// The number of what is at a point.
    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        let area = self.area(around);
        for which in STYLE..COUNT {
            if Self::button(area, which).contains(x, y) {
                return Some(which);
            }
        }
        if !Self::grid(area).contains(x, y) {
            return None;
        }
        self.matches().iter().enumerate().find_map(|(at, &place)| {
            let cell = self.cell(area, at).inside(2);
            cell.contains(x, y).then_some(place)
        })
    }

    fn act(&mut self, which: usize) -> Option<Order> {
        match which {
            STYLE => Some(Order::Open(Kind::Style)),
            SETTINGS => Some(Order::Start("settings", "")),
            POWER => Some(Order::Open(Kind::Power)),
            _ => apps::ALL
                .get(which)
                .map(|app| Order::Start(app.program, app.argument)),
        }
    }

    /// Keeps the chosen app in the rows that are shown.
    fn follow(&mut self, around: &Around) {
        let (rows, shown) = self.rows(around);
        let row = self.chosen / COLUMNS;
        self.first_row = self
            .first_row
            .min(row)
            .max((row + 1).saturating_sub(shown))
            .min(rows.saturating_sub(shown));
    }

    fn search_changed(&mut self) {
        self.chosen = 0;
        self.first_row = 0;
        self.touches.focus = None;
    }

    fn move_choice(&mut self, code: u16, around: &Around) {
        let count = self.matches().len();
        if let Some(focus) = self.touches.focus {
            // On the buttons at the bottom.
            match code {
                keys::LEFT => self.touches.focus = Some(focus.max(STYLE + 1) - 1),
                keys::RIGHT => self.touches.focus = Some((focus + 1).min(POWER)),
                keys::UP if count > 0 => self.touches.focus = None,
                _ => {}
            }
            return;
        }
        if count == 0 {
            if code == keys::DOWN {
                self.touches.focus = Some(STYLE);
            }
            return;
        }
        let last = count - 1;
        match code {
            keys::LEFT => self.chosen = self.chosen.saturating_sub(1),
            keys::RIGHT => self.chosen = (self.chosen + 1).min(last),
            keys::UP => {
                if self.chosen >= COLUMNS {
                    self.chosen -= COLUMNS;
                }
            }
            keys::DOWN => {
                if self.chosen / COLUMNS == last / COLUMNS {
                    self.touches.focus = Some(STYLE);
                } else {
                    self.chosen = (self.chosen + COLUMNS).min(last);
                }
            }
            _ => {}
        }
        self.follow(around);
    }

    fn draw_search(&self, canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let pill = Area::new(
            area.x + PADDING,
            area.y + PADDING,
            area.width - 2 * PADDING,
            SEARCH_HEIGHT,
        );
        canvas.round(pill, SEARCH_HEIGHT / 2, scheme.container_highest, 224);
        let icon = Area::new(pill.x + 16, pill.y + 14, 24, 24);
        canvas.icon(icon, 24, Icon::SEARCH, scheme.primary);
        let left = pill.x + 52;
        let room = pill.width - 52 - 24;
        let style = Style::HEADING;
        let y = pill.y + (SEARCH_HEIGHT - style.line_height()) / 2;
        // A long search shows its end, where the typing happens.
        let mut shown = self.query.as_str();
        while text::width(style, shown) > room {
            let mut characters = shown.chars();
            characters.next();
            shown = characters.as_str();
        }
        let end = if shown.is_empty() {
            canvas.write(
                left + 6,
                y,
                style,
                "Search your apps",
                scheme.on_surface_quiet,
            );
            left
        } else {
            canvas.write(left, y, style, shown, scheme.on_surface) + 2
        };
        canvas.round(Area::new(end, pill.y + 15, 2, 22), 1, scheme.primary, 256);
    }

    fn draw_app(&self, canvas: &mut Canvas, around: &Around, cell: Area, place: usize, app: &App) {
        let scheme = around.scheme;
        let is_chosen =
            self.touches.focus.is_none() && self.matches().get(self.chosen) == Some(&place);
        let feel = self.touches.feel(place, is_chosen);
        let tile = controls::squeeze(cell.inside(3), feel, 3);
        let soft = (feel.on.clamp(0, 256) * 30 / 256) as u32;
        canvas.round(tile, 16, scheme.on_surface, soft);
        controls::light(canvas, tile, 16, scheme.on_surface, feel);
        let (fill, ink) = scheme.accent(app.accent);
        let center = (cell.x + cell.width / 2, cell.y + 45);
        let radius = 32 - (feel.press * 3 / 256) + (feel.on * 2 / 256);
        canvas.shape_between(
            center,
            radius,
            Shape::Circle,
            Shape::Cookie(9),
            feel.on.clamp(0, 256),
            feel.on * 114 / 256,
            fill,
            256,
        );
        let icon = Area::new(center.0 - 16, center.1 - 16, 32, 32);
        let picture = if is_chosen { app.icon_filled } else { app.icon };
        canvas.icon(icon, 30, picture, ink);
        let name = Area::new(
            cell.x + 6,
            cell.y + 84,
            cell.width - 12,
            Style::LABEL.line_height(),
        );
        canvas.write_in(name, Style::LABEL, app.name, scheme.on_surface);
    }

    fn draw_bottom(&self, canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let top = area.bottom() - 20 - ROW_HEIGHT;
        let sign = Area::new(area.x + PADDING, top, 44, 44);
        crate::look::milo::draw(canvas, sign, 44, scheme);
        // The name below the logo is that of the user, if there is one.
        let small = Style::SMALL.line_height();
        let height = if around.user.is_empty() {
            ROW_HEIGHT
        } else {
            ROW_HEIGHT - small
        };
        let name = Area::new(area.x + PADDING + 56, top, 240, height);
        canvas.write_left(name, Style::TITLE, "milo", scheme.on_surface);
        let user = Area::new(name.x, top + ROW_HEIGHT - small, name.width, small);
        canvas.write_left(user, Style::SMALL, around.user, scheme.on_surface_quiet);
        let paint = Paint::tonal(scheme);
        for (which, icon) in [
            (STYLE, Icon::PALETTE),
            (SETTINGS, Icon::SETTINGS),
            (POWER, Icon::POWER),
        ] {
            controls::round_button(
                canvas,
                Self::button(area, which),
                (icon, icon),
                paint,
                self.touches.feel(which, false),
                self.touches.focus == Some(which),
                scheme,
            );
        }
    }
}

impl Panel for Launcher {
    fn area(&self, around: &Around) -> Area {
        let full = self.full_height(around);
        let height = self.height.map_or(full, |spring| spring.value());
        let bottom = controls::above_taskbar(around.screen.1);
        Area::new(controls::EDGE, bottom - height, WIDTH, height)
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let area = self.area(around);
        self.draw_search(canvas, around, area);
        let grid = Self::grid(area);
        // While the panel changes its height, apps only show where they fit.
        let clip = canvas.clip;
        canvas.clip = clip.overlap(&grid);
        let matches = self.matches();
        if matches.is_empty() {
            let room = Area {
                height: EMPTY_HEIGHT,
                ..grid
            };
            controls::empty(
                canvas,
                room,
                around.scheme,
                Icon::SEARCH,
                "Nothing found",
                "Try another name",
            );
        }
        for (at, &place) in matches.iter().enumerate() {
            let cell = self.cell(area, at);
            if let Some(app) = apps::ALL.get(place) {
                self.draw_app(canvas, around, cell, place, app);
            }
        }
        canvas.clip = clip;
        self.draw_bottom(canvas, around, area);
    }

    fn step(&mut self, milliseconds: u32, around: &Around) -> bool {
        let full = self.full_height(around);
        let height = self.height.get_or_insert(Spring::new(full, 80, 420));
        height.go_to(full);
        let mut moving = height.step(milliseconds);
        let chosen = self.matches().get(self.chosen).copied();
        let focus = self.touches.focus;
        moving |= self.touches.step(milliseconds, COUNT, |i| {
            focus.is_none() && chosen == Some(i)
        });
        moving
    }

    fn point(&mut self, x: i32, y: i32, _is_down: bool, around: &Around) -> (bool, Option<Order>) {
        let over = self.at(x, y, around);
        let is_new = self.touches.point(over);
        if is_new && let Some(at) = self.matches().iter().position(|&place| Some(place) == over) {
            self.chosen = at;
        }
        (is_new, None)
    }

    fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        self.touches.click(at);
        None
    }

    fn release(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        let which = self.touches.release(at)?;
        self.act(which)
    }

    fn press(&mut self, key: KeyEvent, around: &Around) -> Option<Order> {
        if !key.is_pressed {
            return None;
        }
        // The pointer resting somewhere should not fight with the keys.
        self.touches.over = None;
        match key.code {
            keys::ENTER => {
                let which = match self.touches.focus {
                    Some(focus) => focus,
                    None => *self.matches().get(self.chosen)?,
                };
                self.touches.tap(which);
                return self.act(which);
            }
            keys::LEFT | keys::RIGHT | keys::UP | keys::DOWN => self.move_choice(key.code, around),
            keys::TAB => {
                let backwards = key.held & KeyEvent::SHIFT != 0;
                self.touches.focus = match (self.touches.focus, backwards) {
                    (None, false) => Some(STYLE),
                    (None, true) => Some(POWER),
                    (Some(STYLE), true) | (Some(POWER), false) => None,
                    (Some(focus), false) => Some(focus + 1),
                    (Some(focus), true) => Some(focus - 1),
                };
            }
            keys::BACKSPACE => {
                self.query.pop();
                self.search_changed();
            }
            _ => {
                let commands = KeyEvent::CONTROL | KeyEvent::ALT | KeyEvent::WINDOWS;
                let character = key.character;
                if key.held & commands == 0
                    && !character.is_control()
                    && !(character == ' ' && self.query.is_empty())
                    && self.query.chars().count() < LONGEST
                {
                    self.query.push(character);
                    self.search_changed();
                }
            }
        }
        None
    }

    fn wheel(&mut self, lines: i32, around: &Around) -> bool {
        let (rows, shown) = self.rows(around);
        let most = rows.saturating_sub(shown) as i32;
        let next = (self.first_row as i32 + lines.signum()).clamp(0, most) as usize;
        let is_new = next != self.first_row;
        self.first_row = next;
        is_new
    }
}
