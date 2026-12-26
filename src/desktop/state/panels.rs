//! Opening and closing the panels of glass, and doing what they ask for. Only
//! one is open at a time.

use super::Desktop;
use crate::bars::status::Tailscale;
use crate::look::scene::layer;
use crate::look::style::Style;
use crate::panels::info::Info;
use crate::panels::launcher::Launcher;
use crate::panels::month::Month;
use crate::panels::notices::Notices;
use crate::panels::panel::{Around, Kind, Order, Panel};
use crate::panels::power::Power;
use crate::panels::quick::Quick;
use alloc::boxed::Box;
use alloc::format;
use uno::drawing::{Area, Canvas};
use uno::motion::Spring;
use uno::screen::KeyEvent;
use uno::{sound, tailscale};

/// The way in, for the springs.
const WHOLE: i32 = 4096;
/// How big a panel is when it starts to grow out of its button.
const START: i32 = WHOLE * 3 / 10;

pub struct Open {
    pub kind: Kind,
    pub panel: Box<dyn Panel>,
    pub spring: Spring,
    pub is_closing: bool,
    /// Where it was drawn last.
    pub area: Area,
    /// The button that it grows out of.
    pub anchor: Area,
}

impl Open {
    fn start_point(&self) -> (i32, i32) {
        (
            self.anchor.x + self.anchor.width / 2,
            self.anchor.y + self.anchor.height / 2,
        )
    }

    /// Where it shows while it comes or goes, and how much of it.
    pub fn lift(&self) -> (Area, u32) {
        let way = self.spring.value();
        let scale = i64::from(START + (WHOLE - START) * way.clamp(-200, 4500) / WHOLE);
        let toward =
            |from: i32, to: i32| from + (i64::from(to - from) * scale / i64::from(WHOLE)) as i32;
        let from = self.start_point();
        let area = Area::new(
            toward(from.0, self.area.x),
            toward(from.1, self.area.y),
            (i64::from(self.area.width) * scale / i64::from(WHOLE)) as i32,
            (i64::from(self.area.height) * scale / i64::from(WHOLE)) as i32,
        );
        (area, ((way * 2).clamp(0, WHOLE) / 16) as u32)
    }

    pub fn is_at_rest(&self) -> bool {
        !self.is_closing && self.spring.value() == self.spring.target()
    }

    /// Everything that its movement can touch.
    fn reach(&self) -> Area {
        let from = self.start_point();
        let start = Area::new(from.0, from.1, 1, 1);
        self.area.around(&start).inside(-16)
    }
}

/// What the panels get to see.
macro_rules! around {
    ($desktop:expr, $anchor:expr) => {
        Around {
            scheme: &$desktop.scheme,
            screen: $desktop.size,
            pointer: (i32::from($desktop.mouse.x), i32::from($desktop.mouse.y)),
            now: uno::uptime(),
            status: &$desktop.status,
            choices: &$desktop.choices,
            messages: $desktop.messages.all(),
            windows: &$desktop.open_windows,
            user: &$desktop.guard.name,
            anchor: $anchor,
        }
    };
}

fn make(kind: Kind) -> Box<dyn Panel> {
    match kind {
        Kind::Launcher => Box::new(Launcher::new()),
        Kind::Quick => Box::new(Quick::new()),
        Kind::Notices => Box::new(Notices::new()),
        Kind::Style => Box::new(Style::new()),
        Kind::Month => Box::new(Month::new()),
        Kind::Power => Box::new(Power::new()),
        Kind::Info => Box::new(Info::new()),
    }
}

impl Desktop {
    /// The panel that is open or opening.
    pub fn open_kind(&self) -> Option<Kind> {
        let open = self.panel.as_ref().filter(|open| !open.is_closing);
        open.map(|open| open.kind)
    }

    pub fn is_launcher_open(&self) -> bool {
        self.open_kind() == Some(Kind::Launcher)
    }

    pub fn panel_at(&self, x: i32, y: i32) -> bool {
        let open = self.panel.as_ref().filter(|open| !open.is_closing);
        open.is_some_and(|open| open.area.contains(x, y))
    }

    /// `button` is what was clicked, if it was not a key.
    pub fn toggle_panel(&mut self, kind: Kind, button: Option<Area>) {
        if self.open_kind() == Some(kind) {
            self.close_panel();
        } else {
            self.open_panel(kind, button);
        }
    }

    /// The button that a panel belongs to.
    fn anchor(&self, kind: Kind) -> Area {
        let top = self.top_layout();
        match kind {
            Kind::Launcher => self.layout.milo,
            Kind::Month => top.time,
            Kind::Quick => top.quick,
            Kind::Notices => top.island,
            Kind::Info => top.info,
            // These are opened from another panel.
            Kind::Style | Kind::Power => match &self.panel {
                Some(open) => open.anchor,
                None => self.layout.milo,
            },
        }
    }

    pub fn open_panel(&mut self, kind: Kind, button: Option<Area>) {
        if self.open_kind() == Some(kind) {
            return;
        }
        self.end_switch(false);
        let panel = make(kind);
        let anchor = button.unwrap_or_else(|| self.anchor(kind));
        self.remove_panel();
        if kind == Kind::Notices {
            self.messages.mark_seen();
            self.island.dismiss();
            self.damage_topbar();
        }
        let mut spring = Spring::new(0, 75, 420);
        spring.go_to(WHOLE);
        let area = panel.area(&around!(self, anchor));
        let open = Open {
            kind,
            panel,
            spring,
            is_closing: false,
            area,
            anchor,
        };
        self.scene.damage(open.reach(), layer::PANEL);
        self.panel = Some(open);
        self.scene.panel.is_stale = true;
        self.taskbar
            .turn
            .go_to(if kind == Kind::Launcher { 1024 } else { 0 });
        self.damage_taskbar();
    }

    pub fn close_panel(&mut self) {
        let Some(open) = &mut self.panel else {
            return;
        };
        if !open.is_closing {
            open.is_closing = true;
            let mut spring = Spring::new(open.spring.value(), 90, 500);
            spring.go_to(0);
            open.spring = spring;
            self.taskbar.turn.go_to(0);
            self.damage_taskbar();
        }
    }

    /// Takes the panel away at once.
    pub fn remove_panel(&mut self) {
        if let Some(open) = self.panel.take() {
            self.scene.damage(open.reach(), layer::PANEL);
        }
    }

    /// Moves what is in the panel and the panel itself. Returns whether something
    /// still moves.
    pub fn step_panel(&mut self, milliseconds: u32) -> bool {
        let Some(anchor) = self.panel.as_ref().map(|open| open.anchor) else {
            return false;
        };
        let around = around!(self, anchor);
        let Some(open) = &mut self.panel else {
            return false;
        };
        let was = open.spring.value();
        let is_lifting = open.spring.step(milliseconds);
        if open.is_closing && (!is_lifting || open.spring.value() <= 200) {
            self.remove_panel();
            return true;
        }
        let moves = open.panel.step(milliseconds, &around);
        let area = open.panel.area(&around);
        let mut before = None;
        if area != open.area {
            before = Some(open.reach());
            open.area = area;
        }
        // The last step of the movement still has to be shown.
        if moves || before.is_some() || open.spring.value() != was {
            let reach = open.reach();
            let damage = before.map_or(reach, |before| before.around(&reach));
            self.scene.damage(damage, layer::PANEL);
        }
        is_lifting || moves
    }

    pub fn damage_panel(&mut self) {
        if let Some(open) = &self.panel {
            let area = if open.is_at_rest() {
                open.area
            } else {
                open.reach()
            };
            self.scene.damage(area, layer::PANEL);
        }
    }

    pub fn draw_panel(&self, pixels: &mut [u32], clip: Area) {
        if let Some(open) = &self.panel {
            let mut canvas = Canvas::new(pixels, self.size.0 as u32, self.size.1 as u32);
            canvas.clip = clip;
            open.panel.draw(&mut canvas, &around!(self, open.anchor));
        }
    }

    /// Lets the open panel do something, and follows what it says.
    fn ask_panel(&mut self, ask: impl FnOnce(&mut dyn Panel, &Around) -> (bool, Option<Order>)) {
        let Some(anchor) = self.panel.as_ref().map(|open| open.anchor) else {
            return;
        };
        let around = around!(self, anchor);
        let Some(open) = &mut self.panel else {
            return;
        };
        if open.is_closing {
            return;
        }
        let (is_new, order) = ask(open.panel.as_mut(), &around);
        if is_new {
            self.damage_panel();
        }
        self.order(order);
    }

    pub fn wheel_panel(&mut self, lines: i32) {
        self.ask_panel(|panel, around| (panel.wheel(lines, around), None));
    }

    pub fn point_panel(&mut self, x: i32, y: i32, is_down: bool) {
        self.ask_panel(|panel, around| panel.point(x, y, is_down, around));
    }

    pub fn click_panel(&mut self, x: i32, y: i32) {
        self.ask_panel(|panel, around| (true, panel.click(x, y, around)));
    }

    pub fn release_panel(&mut self, x: i32, y: i32) {
        self.ask_panel(|panel, around| (true, panel.release(x, y, around)));
    }

    pub fn press_panel(&mut self, key: KeyEvent) {
        self.ask_panel(|panel, around| (true, panel.press(key, around)));
    }

    pub fn order(&mut self, order: Option<Order>) {
        let Some(order) = order else {
            return;
        };
        match order {
            Order::Start(name, argument) => {
                self.close_panel();
                self.start(name, argument);
            }
            Order::Close => self.close_panel(),
            Order::Open(kind) => self.open_panel(kind, None),
            Order::Raise(id) => {
                self.close_panel();
                self.raise(id);
            }
            Order::SetVolume(volume) => {
                let volume = volume.min(100);
                if sound::set_volume(volume).is_ok() && self.status.volume != Some(volume) {
                    self.status.volume = Some(volume);
                    let text = format!("Volume {volume}%");
                    self.island.show(None, text, uno::uptime());
                    self.damage_topbar();
                    self.damage_panel();
                }
            }
            Order::Tailscale(is_on) => {
                let command = if is_on { "up" } else { "down" };
                let _ = tailscale::ask(command, &mut [0; 64], 500);
                // The panel shows it without waiting for the next look.
                self.status.tailscale = if is_on {
                    Tailscale::Connecting
                } else {
                    Tailscale::Off
                };
                self.damage_panel();
            }
            Order::Choose(choices) => {
                self.choose(choices);
                self.damage_panel();
            }
            Order::ClearMessages => {
                self.messages.clear();
                self.island.dismiss();
                self.damage_topbar();
                self.damage_panel();
            }
            Order::Spark => {
                if let Some(live) = &mut self.backdrop.live {
                    live.add_spark();
                }
            }
            Order::TurnOff => self.turn_off(),
            Order::Sleep => {
                self.close_panel();
                self.sleep();
            }
            Order::Restart => self.restart(),
            Order::Lock => self.lock(),
            Order::SignOut => self.sign_out(),
            Order::Leave => self.is_done = true,
        }
    }
}
