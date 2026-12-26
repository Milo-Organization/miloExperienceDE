//! What the mouse does: hovering, clicking and dragging.

use super::Desktop;
use crate::bars::taskbar::Hit;
use crate::bars::topbar;
use crate::frames::window::{Fit, GRIP, HEADER, SMALLEST, Sign, Window};
use crate::look::glass::{self, GlassStyle};
use crate::look::pointer::Shape;
use crate::look::scene::layer;
use crate::panels::apps;
use crate::panels::panel::Kind;
use uno::drawing::Area;
use uno::motion::Spring;
use uno::screen::Mouse;
use uno::windows::Event;

/// Twice within this time and this close is a double click.
const DOUBLE_CLICK: u64 = 400;

/// What the mouse is doing while a button is held down.
#[derive(Clone, Copy)]
pub enum Drag {
    /// The place of the pointer in the window, and where the drag began.
    Move {
        id: u64,
        x: i32,
        y: i32,
        from: (i32, i32),
        /// It has moved away from where it began.
        is_moving: bool,
    },
    /// Which edges move: left, right, top, bottom.
    Size {
        id: u64,
        edges: [bool; 4],
        outline: Area,
    },
    /// The window gets everything until the button is up.
    Inside {
        id: u64,
    },
    /// The panel gets everything until the button is up.
    Panel,
    /// A button in the taskbar that acts when the pointer is still on it.
    Taskbar(Hit),
    /// A shape of the live wallpaper is held, and when it moved last.
    Fling(u64),
    Nothing,
}

/// The glass that shows where a dragged window would go.
pub struct Preview {
    pub area: Area,
    pub fit: Option<Fit>,
    pub spring: Spring,
}

impl Preview {
    pub fn new() -> Self {
        Self {
            area: Area::default(),
            fit: None,
            spring: Spring::new(0, 100, 1200),
        }
    }

    pub fn alpha(&self) -> u32 {
        self.spring.value().clamp(0, 256) as u32
    }
}

fn edge_shape(edges: [bool; 4]) -> Shape {
    let [left, right, top, bottom] = edges;
    if (left && top) || (right && bottom) {
        Shape::Falling
    } else if (right && top) || (left && bottom) {
        Shape::Rising
    } else if left || right {
        Shape::Across
    } else if top || bottom {
        Shape::Down
    } else {
        Shape::Arrow
    }
}

/// The edges of a window that a place next to it pulls at.
fn edges_at(frame: Area, x: i32, y: i32) -> [bool; 4] {
    [
        x < frame.x,
        x >= frame.right(),
        y < frame.y + 3,
        y >= frame.bottom(),
    ]
}

impl Desktop {
    pub fn move_mouse(&mut self, new: Mouse) {
        let old = core::mem::replace(&mut self.mouse, new);
        self.damage_pointer(&old);
        if self.point_guarded(&old) {
            self.point_out();
            self.damage_pointer(&new);
            return;
        }
        let (x, y) = (i32::from(new.x), i32::from(new.y));
        let turned = new.wheel.wrapping_sub(old.wheel) as i8;
        if turned != 0 {
            self.wheel(x, y, -3 * i32::from(turned));
        }
        let is_down = |mouse: &Mouse| mouse.buttons & 1 != 0;
        // Clicking while the Windows key is held is not pressing it alone.
        if new.buttons != 0 && self.windows_key.is_some() {
            self.windows_key = Some(false);
        }
        if is_down(&new) && !is_down(&old) {
            self.click(x, y);
        } else if new.buttons & !1 != 0 && old.buttons & !1 == 0 {
            self.other_click(x, y);
        }
        self.point(x, y);
        if is_down(&old) && !is_down(&new) {
            self.release(x, y);
        }
        if new.buttons == 0 {
            self.end_drag();
        }
        self.damage_pointer(&new);
    }

    fn damage_pointer(&mut self, mouse: &Mouse) {
        let area = self
            .pointer
            .area(self.pointer_shape, mouse.x.into(), mouse.y.into());
        self.scene.damage(area, layer::POINTER);
    }

    fn wheel(&mut self, x: i32, y: i32, lines: i32) {
        if self.panel_at(x, y) {
            self.wheel_panel(lines);
        } else if let Some(place) = self.window_at(x, y) {
            self.windows[place].tell(Event::Wheel(lines));
        }
    }

    /// The window at a place, with the room around it for sizing.
    pub fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.is_bare() && (self.layout.covers(x, y) || y < topbar::HEIGHT) {
            return None;
        }
        self.windows.iter().rposition(|window| {
            let grip = if window.fit == Fit::Free { GRIP } else { 0 };
            window.is_visible() && window.frame().inside(-grip).contains(x, y)
        })
    }

    /// Which panel a click at this place would open or close, and the button
    /// that it belongs to.
    fn toggled_at(&self, x: i32, y: i32) -> Option<(Kind, Area)> {
        if self.is_bare() {
            return None;
        }
        if y < topbar::HEIGHT {
            let layout = self.top_layout();
            let hit = layout.hit(x, y)?;
            let kind = match hit {
                topbar::Hit::Time => Kind::Month,
                topbar::Hit::Island => Kind::Notices,
                topbar::Hit::Battery | topbar::Hit::Quick => Kind::Quick,
                topbar::Hit::Info => Kind::Info,
                topbar::Hit::Layout => return None,
            };
            return Some((kind, layout.area(hit)));
        }
        match self.layout.hit(x, y)? {
            Hit::Milo => Some((Kind::Launcher, self.layout.milo)),
            Hit::Clock => Some((Kind::Month, self.layout.clock)),
            _ => None,
        }
    }

    fn click(&mut self, x: i32, y: i32) {
        if let Some(switcher) = &mut self.switcher {
            if let Some(place) = switcher.at(self.size, x, y) {
                switcher.chosen = place;
            }
            self.end_switch(true);
            return;
        }
        if self.panel_at(x, y) {
            self.drag = Drag::Panel;
            self.click_panel(x, y);
            return;
        }
        if let Some(kind) = self.open_kind() {
            let button = self.panel.as_ref().map(|open| open.anchor);
            self.close_panel();
            let toggled = self.toggled_at(x, y);
            // The same button again only closes it.
            if toggled.is_some_and(|(other, area)| other == kind && button == Some(area)) {
                return;
            }
        }
        if y < topbar::HEIGHT && !self.is_bare() {
            if self.top_layout().hit(x, y) == Some(topbar::Hit::Layout) {
                let _ = uno::system::use_layout(None);
                self.read_status();
            } else if let Some((kind, button)) = self.toggled_at(x, y) {
                self.toggle_panel(kind, Some(button));
            }
            return;
        }
        if self.layout.covers(x, y) && !self.is_bare() {
            if let Some(hit) = self.layout.hit(x, y) {
                self.drag = Drag::Taskbar(hit);
            }
            return;
        }
        match self.window_at(x, y) {
            Some(place) => self.click_window(place, x, y),
            None => self.click_wallpaper(x, y),
        }
    }

    fn click_window(&mut self, place: usize, x: i32, y: i32) {
        let id = self.windows[place].id;
        self.raise(id);
        let Some(window) = self.windows.last() else {
            return;
        };
        let (frame, content, fit) = (window.frame(), window.content, window.fit);
        if let Some(sign) = window.sign_at(x, y) {
            match sign {
                Sign::Hide => self.hide(id),
                Sign::Enlarge => self.enlarge(id),
                Sign::Close => self.close(id),
            }
            return;
        }
        if content.contains(x, y) {
            self.drag = Drag::Inside { id };
            return;
        }
        if fit == Fit::Free {
            let edges = edges_at(frame, x, y);
            if edges.contains(&true) {
                self.drag = Drag::Size {
                    id,
                    edges,
                    outline: frame,
                };
                return;
            }
        }
        // Twice on the header makes it as big as possible.
        let now = uno::uptime();
        let (since, old_x, old_y) = self.last_click;
        self.last_click = (now, x, y);
        if now - since < DOUBLE_CLICK && (x - old_x).abs() + (y - old_y).abs() < 8 {
            self.last_click = (0, 0, 0);
            self.enlarge(id);
        } else {
            self.drag = Drag::Move {
                id,
                x: x - content.x,
                y: y - content.y,
                from: (x, y),
                is_moving: false,
            };
        }
    }

    /// The other buttons are for what is in the windows, and for a new window
    /// of an app in the taskbar.
    fn other_click(&mut self, x: i32, y: i32) {
        if self.layout.covers(x, y) && !self.is_bare() {
            if let Some(Hit::App(app) | Hit::Tray(app)) = self.layout.hit(x, y) {
                let app = &apps::ALL[app];
                self.start(app.program, app.argument);
            }
            return;
        }
        if self.panel_at(x, y) {
            return;
        }
        if let Some(place) = self.window_at(x, y) {
            let id = self.windows[place].id;
            if self.windows[place].content.contains(x, y) {
                self.drag = Drag::Inside { id };
            }
            self.raise(id);
        }
    }

    fn release(&mut self, x: i32, y: i32) {
        match self.drag {
            Drag::Panel => self.release_panel(x, y),
            Drag::Taskbar(hit) if self.layout.hit(x, y) == Some(hit) => self.click_taskbar(hit),
            _ => {}
        }
    }

    fn click_taskbar(&mut self, hit: Hit) {
        match hit {
            Hit::Milo => self.toggle_panel(Kind::Launcher, Some(self.layout.milo)),
            Hit::Clock => self.toggle_panel(Kind::Month, Some(self.layout.clock)),
            Hit::App(app) => self.click_app(app),
            Hit::Tray(app) => {
                let mut of_app = self.windows.iter().rev();
                let top = of_app.find(|window| window.app == app && window.memory.is_some());
                if let Some(id) = top.map(|window| window.id) {
                    self.raise(id);
                }
            }
        }
    }

    /// Starts an app, brings it to the front, or hides it if it is there.
    pub fn click_app(&mut self, app: usize) {
        let is_of_app = |window: &&Window| window.app == app && window.memory.is_some();
        let top = self.windows.iter().rev().find(is_of_app);
        let Some(top) = top.map(|window| window.id) else {
            let app = &apps::ALL[app];
            self.start(app.program, app.argument);
            return;
        };
        if self.active().is_some_and(|window| window.app == app) {
            // With more than one, the next one comes to the front.
            let next = self
                .windows
                .iter()
                .filter(is_of_app)
                .find(|window| window.is_visible() && window.id != top)
                .map(|window| window.id);
            match next {
                Some(next) => self.raise(next),
                None => self.hide(top),
            }
        } else {
            self.raise(top);
        }
    }

    /// The pointer is somewhere: what is under it answers, and drags go on.
    fn point(&mut self, x: i32, y: i32) {
        let is_down = self.mouse.buttons & 1 != 0;
        self.peek(y);
        self.point_panel(x, y, matches!(self.drag, Drag::Panel) && is_down);
        let is_over_panel = self.panel_at(x, y);

        let is_busy = !matches!(self.drag, Drag::Nothing | Drag::Taskbar(_));
        let hit = if is_over_panel || is_busy || self.is_bare() {
            None
        } else {
            self.layout.hit(x, y)
        };
        let is_pressed = matches!(self.drag, Drag::Taskbar(of) if hit == Some(of)) && is_down;
        let had_label = crate::bars::taskbar::label(&self.layout, &self.taskbar).is_some();
        if self.taskbar.point(hit, is_pressed, uno::uptime()) || had_label {
            self.damage_taskbar();
        }

        let top = (y < topbar::HEIGHT && !is_over_panel && !is_busy && !self.is_bare())
            .then(|| self.top_layout().hit(x, y))
            .flatten();
        if top != self.hover_top {
            self.hover_top = top;
            self.damage_topbar();
        }

        if let Some(switcher) = &mut self.switcher
            && let Some(place) = switcher.at(self.size, x, y)
            && place != switcher.chosen
        {
            switcher.chosen = place;
            self.damage_switcher();
        }

        self.continue_drag(x, y);
        self.point_windows(x, y, is_over_panel);
    }

    /// The bottom edge brings the bars back over a full screen window, and they
    /// stay while the pointer is at one of them.
    fn peek(&mut self, y: i32) {
        if y >= self.size.1 - 4 {
            self.is_peeking = true;
        } else if y >= topbar::HEIGHT && y < self.layout.bar.y - 8 {
            self.is_peeking = false;
        }
        self.follow_bars();
    }

    /// Nothing is under the pointer, because something else covers it.
    fn point_out(&mut self) {
        self.pointer_shape = Shape::Arrow;
        self.leave(None);
        if self.hover_sign.take().is_some() || self.hover_top.take().is_some() {
            self.scene.everything();
        }
    }

    /// The signs under the pointer, and the shape of the pointer.
    fn point_windows(&mut self, x: i32, y: i32, is_over_panel: bool) {
        let place = if is_over_panel || self.switcher.is_some() {
            None
        } else {
            self.window_at(x, y)
        };
        let mut shape = Shape::Arrow;
        let mut sign = None;
        match self.drag {
            Drag::Size { edges, .. } => shape = edge_shape(edges),
            Drag::Nothing => {
                if let Some(place) = place {
                    let window = &self.windows[place];
                    sign = window.sign_at(x, y).map(|sign| (window.id, sign));
                    if window.fit == Fit::Free && !window.content.contains(x, y) && sign.is_none() {
                        shape = edge_shape(edges_at(window.frame(), x, y));
                    }
                }
            }
            _ => {}
        }
        if shape != self.pointer_shape {
            let area = self.pointer.area(self.pointer_shape, x, y);
            self.scene.damage(area, layer::POINTER);
            self.pointer_shape = shape;
        }
        if sign != self.hover_sign {
            for (id, _) in [self.hover_sign, sign].into_iter().flatten() {
                if let Some(place) = self.place_of(id) {
                    let header = self.windows[place].header();
                    self.scene.damage(header, layer::WINDOWS);
                }
            }
            self.hover_sign = sign;
        }
        if matches!(self.drag, Drag::Nothing) {
            self.leave(place);
            self.tell_mouse(place, x, y);
        }
    }

    /// The window that the pointer has left gets one last word from a place
    /// outside of it, so that nothing in it stays lit.
    fn leave(&mut self, place: Option<usize>) {
        let now = place.map(|place| self.windows[place].id);
        if let Some(before) = self.told.filter(|&before| Some(before) != now)
            && let Some(place) = self.place_of(before)
        {
            self.windows[place].tell(Event::Mouse {
                x: -1,
                y: -1,
                buttons: 0,
            });
        }
        self.told = now;
    }

    fn tell_mouse(&self, place: Option<usize>, x: i32, y: i32) {
        if let Some(place) = place {
            let window = &self.windows[place];
            window.tell(Event::Mouse {
                x: x - window.content.x,
                y: y - window.content.y,
                buttons: self.mouse.buttons,
            });
        }
    }

    fn continue_drag(&mut self, x: i32, y: i32) {
        let mut drag = self.drag;
        match &mut drag {
            Drag::Move {
                id,
                x: from_x,
                y: from_y,
                from,
                is_moving,
            } => {
                *is_moving |= (x - from.0).abs() + (y - from.1).abs() > 4;
                if *is_moving && let Some(place) = self.place_of(*id) {
                    self.move_window(place, x, y, from_x, *from_y);
                    self.set_preview(self.fit_at(x, y));
                }
            }
            Drag::Size { edges, outline, .. } => {
                let before = *outline;
                let room = self.room();
                let (right, bottom) = (outline.right(), outline.bottom());
                let least = (SMALLEST.0, SMALLEST.1 + HEADER);
                if edges[0] {
                    outline.x = x.min(right - least.0);
                    outline.width = right - outline.x;
                }
                if edges[1] {
                    outline.width = (x.min(self.size.0) - outline.x).max(least.0);
                }
                if edges[2] {
                    outline.y = y.min(bottom - least.1).max(room.y);
                    outline.height = bottom - outline.y;
                }
                if edges[3] {
                    outline.height = (y.min(room.bottom()) - outline.y).max(least.1);
                }
                let outline = *outline;
                if outline != before {
                    self.scene.damage(before, layer::WINDOWS);
                    self.scene.damage(outline, layer::WINDOWS);
                }
            }
            Drag::Inside { id } => self.tell_mouse(self.place_of(*id), x, y),
            Drag::Fling(last) => {
                let now = uno::uptime();
                let passed = (now - *last).clamp(1, 100) as u32;
                *last = now;
                if let Some(live) = &mut self.backdrop.live {
                    live.drag(x, y, passed);
                }
            }
            Drag::Panel | Drag::Taskbar(_) | Drag::Nothing => {}
        }
        self.drag = drag;
    }

    fn move_window(&mut self, place: usize, x: i32, y: i32, from_x: &mut i32, from_y: i32) {
        // A window that fills a part gets its own size back under the pointer.
        let window = &mut self.windows[place];
        if window.fit != Fit::Free
            && let Some(mut content) = window.before.take()
        {
            let width = i64::from(window.content.width.max(1));
            *from_x = (i64::from(*from_x) * i64::from(content.width) / width) as i32;
            content.x = x - *from_x;
            content.y = y - from_y;
            self.change_size(place, content, Fit::Free);
        }
        let top = self.room().y + HEADER;
        let lowest = self.layout.bar.y.max(top);
        let window = &mut self.windows[place];
        let before = window.reach();
        window.flight = None;
        window.content.x = x - *from_x;
        // The header always has to stay in reach.
        window.content.y = (y - from_y).clamp(top, lowest);
        let after = window.reach();
        if after != before {
            self.scene.damage(before, layer::WINDOWS);
            self.scene.damage(after, layer::WINDOWS);
        }
    }

    /// The top of the screen is the top bar, so touching it counts for all of it.
    fn fit_at(&self, x: i32, y: i32) -> Option<Fit> {
        if x <= 1 {
            Some(Fit::Left)
        } else if x >= self.size.0 - 2 {
            Some(Fit::Right)
        } else if y <= 3 {
            Some(Fit::Enlarged)
        } else {
            None
        }
    }

    fn set_preview(&mut self, fit: Option<Fit>) {
        if fit == self.preview.fit {
            return;
        }
        self.preview.fit = fit;
        self.scene.damage(self.preview.area, layer::WINDOWS);
        match fit {
            Some(fit) => {
                let content = self.fitted(fit);
                let frame = Area::new(
                    content.x,
                    content.y - HEADER,
                    content.width,
                    content.height + HEADER,
                );
                self.preview.area = frame.inside(8);
                self.preview.spring.jump_to(0);
                self.preview.spring.go_to(256);
                self.scene.preview.is_stale = true;
                // The glass has to see all that it reads, at once.
                let style = GlassStyle::panel(&self.scheme);
                let read = glass::needed(self.preview.area, &style);
                self.scene.damage(read, layer::WINDOWS);
            }
            None => self.preview.spring.go_to(0),
        }
    }

    pub fn end_drag(&mut self) {
        match core::mem::replace(&mut self.drag, Drag::Nothing) {
            Drag::Move { id, .. } => {
                if let Some(fit) = self.preview.fit {
                    self.set_preview(None);
                    self.preview.spring.jump_to(0);
                    self.set_fit(id, fit);
                }
            }
            Drag::Size { id, outline, .. } => {
                self.scene.damage(outline, layer::WINDOWS);
                if let Some(place) = self.place_of(id)
                    && outline != self.windows[place].frame()
                {
                    let content = Area {
                        y: outline.y + HEADER,
                        height: outline.height - HEADER,
                        ..outline
                    };
                    self.change_size(place, content, Fit::Free);
                }
            }
            Drag::Fling(_) => {
                if let Some(live) = &mut self.backdrop.live {
                    live.let_go();
                }
            }
            _ => {}
        }
    }

    /// The outline of a window that someone is sizing.
    pub fn outline(&self) -> Option<Area> {
        match self.drag {
            Drag::Size { outline, .. } => Some(outline),
            _ => None,
        }
    }
}
