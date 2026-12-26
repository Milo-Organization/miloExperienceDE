//! What is on the wallpaper: the cards, and the shapes of the live one.

use super::{Desktop, Drag};
use crate::frames::window::Fit;
use crate::look::scene::layer;
use crate::panels::panel::Around;
use uno::drawing::{Area, Canvas};

/// The time between two frames of the live wallpaper, and on battery.
const FRAME: u64 = 16;
const FRAME_ON_BATTERY: u64 = 33;
/// With less battery than this, in percent, it stands still.
const LOW: u8 = 20;

/// What the cards get to see.
macro_rules! around {
    ($desktop:expr) => {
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
            anchor: Area::default(),
        }
    };
}

impl Desktop {
    pub fn draw_cards(&self, canvas: &mut Canvas) {
        self.cards.draw(canvas, &around!(self));
    }

    pub fn damage_cards(&mut self) {
        for area in self.cards.areas(&around!(self)) {
            self.scene.damage(area.inside(-16), layer::CARDS);
        }
    }

    pub fn step_cards(&mut self, milliseconds: u32) -> bool {
        let around = around!(self);
        let moves = self.cards.step(milliseconds, &around);
        if moves || self.cards_moved {
            self.damage_cards();
        }
        self.cards_moved = moves;
        moves
    }

    /// A click where no window is: for a card, or else for the shapes.
    pub fn click_wallpaper(&mut self, x: i32, y: i32) {
        let around = around!(self);
        let is_on_card = self
            .cards
            .areas(&around)
            .iter()
            .any(|area| area.contains(x, y));
        if is_on_card {
            let order = self.cards.click(x, y, &around);
            self.damage_cards();
            self.order(order);
        } else if let Some(live) = &mut self.backdrop.live {
            if live.grab(x, y) {
                self.drag = Drag::Fling(uno::uptime());
            } else {
                live.poke(x, y);
            }
        }
    }

    /// Whether windows hide all of the wallpaper that matters.
    fn is_covered(&self) -> bool {
        let fills = |fit: Fit| {
            self.windows
                .iter()
                .any(|window| window.is_visible() && window.fit == fit)
        };
        fills(Fit::Full) || fills(Fit::Enlarged) || (fills(Fit::Left) && fills(Fit::Right))
    }

    /// Moves the live wallpaper on, if it is time. Returns when it wants to move
    /// again, or `None` while it stands still.
    pub fn step_wallpaper(&mut self, now: u64) -> Option<u64> {
        let battery = self.status.battery.filter(|_| !self.status.is_charging);
        if battery.is_some_and(|percent| percent <= LOW) || self.is_covered() {
            return None;
        }
        let frame = if battery.is_some() {
            FRAME_ON_BATTERY
        } else {
            FRAME
        };
        let live = self.backdrop.live.as_mut()?;
        let passed = now.saturating_sub(self.lived);
        if passed < frame {
            return Some(self.lived + frame);
        }
        // A machine that is too slow takes longer steps.
        live.step(passed.min(64) as u32);
        self.lived = now;
        for area in live.damage() {
            // What a window hides does not have to be drawn.
            let is_hidden = self.windows.iter().any(|window| {
                let frame = window.frame();
                let radius = window.radius();
                let inner = Area::new(
                    frame.x,
                    frame.y + radius,
                    frame.width,
                    frame.height - 2 * radius,
                );
                window.is_visible() && window.flight.is_none() && inner.overlap(&area) == area
            });
            if !is_hidden {
                self.scene.damage(area, layer::WALLPAPER);
            }
        }
        Some(now + frame)
    }
}
