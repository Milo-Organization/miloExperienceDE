//! Which window is in front, and hiding, closing and filling parts of the screen.

use super::Desktop;
use crate::bars::topbar;
use crate::frames::window::{Fit, Flight, Ghost, HEADER, Window, snapshot};
use crate::look::scene::layer;
use alloc::vec::Vec;
use uno::drawing::Area;
use uno::windows::Event;

impl Desktop {
    pub fn place_of(&self, id: u64) -> Option<usize> {
        self.windows.iter().position(|window| window.id == id)
    }

    /// The window that gets what is typed.
    pub fn active(&self) -> Option<&Window> {
        self.windows.last().filter(|window| window.is_visible())
    }

    pub fn active_id(&self) -> u64 {
        self.active().map_or(0, |window| window.id)
    }

    fn damage_window(&mut self, id: u64) {
        if let Some(place) = self.place_of(id) {
            let reach = self.windows[place].reach();
            self.scene.damage(reach, layer::WINDOWS);
        }
    }

    /// Changes the order or visibility of windows, and tells them who is active.
    pub fn rearrange(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.active_id();
        change(self);
        let after = self.active_id();
        if before != after {
            for (id, has_it) in [(before, false), (after, true)] {
                if let Some(place) = self.place_of(id) {
                    self.windows[place].tell(Event::Focus(has_it));
                    self.damage_window(id);
                }
            }
        }
        self.windows_changed();
    }

    pub fn raise(&mut self, id: u64) {
        let Some(place) = self.place_of(id) else {
            return;
        };
        let window = &self.windows[place];
        if place + 1 == self.windows.len() && !window.is_hidden {
            return;
        }
        let icon = self.layout.icon_of(window.app);
        self.rearrange(|desktop| {
            if let Some(place) = desktop.place_of(id) {
                let mut window = desktop.windows.remove(place);
                if window.is_hidden && window.memory.is_some() {
                    window.flight = Some(Flight::from_icon(icon));
                }
                window.is_hidden = false;
                desktop.scene.damage(window.reach(), layer::WINDOWS);
                desktop.windows.push(window);
            }
        });
    }

    /// Keeps the picture of a window to show it going away.
    fn ghost_of(&mut self, id: u64, toward_icon: bool) {
        // Too many at once would take all the time there is.
        if self.ghosts.len() >= 4 {
            return;
        }
        let Some(place) = self.place_of(id) else {
            return;
        };
        let window = &self.windows[place];
        if !window.is_visible() {
            return;
        }
        let is_active = self.active_id() == id;
        let Some(picture) = snapshot(window, &self.scheme, is_active) else {
            return;
        };
        let frame = window.frame();
        let radius = window.radius();
        let ghost = if toward_icon {
            let icon = self.layout.icon_of(window.app);
            Ghost::hiding(picture, frame, icon, radius)
        } else {
            Ghost::closing(picture, frame, radius)
        };
        self.ghosts.push(ghost);
    }

    pub fn hide(&mut self, id: u64) {
        self.ghost_of(id, true);
        self.rearrange(|desktop| {
            if let Some(place) = desktop.place_of(id) {
                let mut window = desktop.windows.remove(place);
                desktop.scene.damage(window.reach(), layer::WINDOWS);
                window.is_hidden = true;
                window.flight = None;
                desktop.windows.insert(0, window);
            }
        });
    }

    pub fn remove(&mut self, id: u64) {
        self.ghost_of(id, false);
        self.rearrange(|desktop| {
            if let Some(place) = desktop.place_of(id) {
                let window = desktop.windows.remove(place);
                desktop.scene.damage(window.reach(), layer::WINDOWS);
            }
        });
    }

    /// Asks the program to close its window. If it does not react, the second
    /// time closes the window without it.
    pub fn close(&mut self, id: u64) {
        let Some(place) = self.place_of(id) else {
            return;
        };
        let now = uno::uptime();
        let window = &mut self.windows[place];
        match window.closing {
            Some(since) if now > since + 1500 => self.remove(id),
            Some(_) => {}
            None => {
                window.closing = Some(now);
                window.tell(Event::Close);
            }
        }
    }

    /// Where windows can be: below the top bar and above the taskbar.
    pub fn room(&self) -> Area {
        let top = topbar::HEIGHT;
        let bottom = self.layout.bar.y - crate::bars::taskbar::GAP;
        Area::new(0, top, self.size.0, bottom - top)
    }

    /// The content of a window that fills a part of the screen.
    pub fn fitted(&self, fit: Fit) -> Area {
        if fit == Fit::Full {
            return Area::new(0, 0, self.size.0, self.size.1);
        }
        let mut frame = self.room();
        match fit {
            Fit::Left => frame.width /= 2,
            Fit::Right => {
                frame.x += frame.width / 2;
                frame.width -= frame.width / 2;
            }
            _ => {}
        }
        Area {
            y: frame.y + HEADER,
            height: frame.height - HEADER,
            ..frame
        }
    }

    /// Fills a part of the screen with a window, or gives it its own place back.
    pub fn set_fit(&mut self, id: u64, fit: Fit) {
        let Some(place) = self.place_of(id) else {
            return;
        };
        let target = self.fitted(fit);
        let window = &mut self.windows[place];
        let content = if fit == Fit::Free {
            let Some(before) = window.before.take() else {
                return;
            };
            before
        } else {
            window.before.get_or_insert(window.content);
            target
        };
        self.change_size(place, content, fit);
    }

    pub fn enlarge(&mut self, id: u64) {
        let Some(place) = self.place_of(id) else {
            return;
        };
        let fit = match self.windows[place].fit {
            Fit::Free => Fit::Enlarged,
            _ => Fit::Free,
        };
        self.set_fit(id, fit);
    }

    /// Gives a window the whole screen, or what it had before that.
    pub fn toggle_full(&mut self, id: u64) {
        let Some(place) = self.place_of(id) else {
            return;
        };
        let window = &mut self.windows[place];
        if window.fit == Fit::Full {
            let before = window.before_full;
            self.set_fit(id, before);
        } else {
            window.before_full = window.fit;
            self.set_fit(id, Fit::Full);
        }
        self.is_peeking = false;
    }

    /// Whether a window has the whole screen and nothing else is to be seen.
    pub fn is_bare(&self) -> bool {
        self.active().is_some_and(|window| window.fit == Fit::Full)
            && !self.is_peeking
            && self.panel.is_none()
            && self.switcher.is_none()
    }

    /// Follows the bars when they go away or come back.
    pub fn follow_bars(&mut self) {
        let is_bare = self.is_bare();
        if is_bare != self.was_bare {
            self.was_bare = is_bare;
            self.hover_top = None;
            self.scene.everything();
        }
    }

    /// Moves a window at once. Its size changes when the program is ready.
    pub fn change_size(&mut self, place: usize, content: Area, fit: Fit) {
        let window = &mut self.windows[place];
        let before = window.reach();
        window.fit = fit;
        window.flight = None;
        window.content.x = content.x;
        window.content.y = content.y;
        let after = window.reach();
        window.tell(Event::Resize {
            width: content.width.max(1) as u32,
            height: content.height.max(1) as u32,
        });
        self.scene.damage(before, layer::WINDOWS);
        self.scene.damage(after, layer::WINDOWS);
        self.damage_topbar();
    }

    /// The windows for Alt and Tab: from the front to the back.
    pub fn switch(&mut self, is_backwards: bool) {
        if self.switcher.is_none() {
            let all: Vec<&Window> = self
                .windows
                .iter()
                .rev()
                .filter(|window| window.memory.is_some())
                .collect();
            if all.is_empty() {
                return;
            }
            self.switcher = Some(crate::panels::switcher::Switcher::new(&all, self.size));
            self.scene.switcher.is_stale = true;
        }
        if let Some(switcher) = &mut self.switcher {
            let count = switcher.ids.len().max(1);
            let step = if is_backwards { count - 1 } else { 1 };
            switcher.chosen = (switcher.chosen + step) % count;
        }
        self.damage_switcher();
    }

    pub fn damage_switcher(&mut self) {
        if let Some(switcher) = &self.switcher {
            let area = switcher.area(self.size);
            self.scene.damage(area, layer::SWITCHER);
        }
    }

    /// Ends Alt and Tab, and brings the chosen window to the front if `pick`.
    pub fn end_switch(&mut self, pick: bool) {
        self.damage_switcher();
        let Some(switcher) = self.switcher.take() else {
            return;
        };
        if pick && let Some(&id) = switcher.ids.get(switcher.chosen) {
            self.raise(id);
        }
    }
}
