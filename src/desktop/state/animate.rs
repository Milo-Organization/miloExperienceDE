//! Lets time pass for everything that moves.

use super::Desktop;
use crate::bars::status::{Network, Status, Tailscale};
use crate::frames::window::Fit;
use crate::look::scene::layer;
use alloc::format;
use alloc::string::String;

/// How often the status of the device gets read.
const STATUS_EVERY: u64 = 1000;
/// How often the shapes of that wallpaper turn a little.
const SHAPES_EVERY: u64 = 2000;
/// The time of one frame.
pub const FRAME: u64 = 16;

/// What has changed that is worth a word in the island for a moment.
fn news(before: &Status, now: &Status) -> Option<String> {
    if let (Some(percent), true) = (now.battery, before.is_charging != now.is_charging) {
        let what = if now.is_charging {
            "Charging"
        } else {
            "Not charging"
        };
        return Some(format!("{what}, {percent}%"));
    }
    if before.network != now.network {
        return Some(match &now.network {
            Network::Wifi(name) => format!("Connected to {name}"),
            Network::Cable => "Connected by cable".into(),
            Network::None => "No network".into(),
        });
    }
    let is_connected = |status: &Status| matches!(status.tailscale, Tailscale::On(_));
    match (is_connected(before), is_connected(now)) {
        (false, true) => return Some("Tailscale is on".into()),
        (true, false) => return Some("Tailscale is off".into()),
        _ if before.tailscale != now.tailscale && now.tailscale == Tailscale::SignIn => {
            return Some("Tailscale needs you to sign in".into());
        }
        _ => {}
    }
    match (before.volume, now.volume) {
        (Some(before), Some(volume)) if before != volume => Some(format!("Volume {volume}%")),
        _ => None,
    }
}

impl Desktop {
    /// Returns how long the desktop can sleep, if nothing else happens.
    pub fn step(&mut self, milliseconds: u32) -> u64 {
        let now = uno::uptime();
        self.follow_bars();
        let mut moves = self.step_windows(milliseconds);
        moves |= self.step_panel(milliseconds);
        moves |= self.step_guard(milliseconds);
        let (is_new, is_moving) = self.island.step(milliseconds, now);
        moves |= is_moving;
        if is_new {
            self.damage_topbar();
        }
        if self.taskbar.step(milliseconds, now) {
            moves = true;
            self.damage_taskbar();
        }
        moves |= self.step_preview(milliseconds);
        moves |= self.step_cards(milliseconds);
        let frame = self.step_wallpaper(now);
        if now >= self.status_read + STATUS_EVERY {
            self.status_read = now;
            self.read_status();
            self.turn_shapes(now);
            self.lock_if_left(now);
        }
        if moves {
            return FRAME;
        }
        let mut wake = self.status_read + STATUS_EVERY;
        if let Some(frame) = frame {
            wake = wake.min(frame);
        }
        for other in [self.taskbar.wakes_at(), self.island.wakes_at()]
            .into_iter()
            .flatten()
        {
            wake = wake.min(other);
        }
        // A sleep up to the next frame of the wallpaper counts as movement.
        let least = if frame.is_some() { 1 } else { FRAME + 1 };
        wake.saturating_sub(uno::uptime())
            .clamp(least, STATUS_EVERY)
    }

    fn step_preview(&mut self, milliseconds: u32) -> bool {
        let before = self.preview.alpha();
        let moves = self.preview.spring.step(milliseconds);
        if self.preview.alpha() != before {
            self.scene.damage(self.preview.area, layer::WINDOWS);
        }
        if self.preview.fit.is_none() && self.preview.alpha() == 0 {
            self.preview.area = Default::default();
        }
        moves
    }

    fn step_windows(&mut self, milliseconds: u32) -> bool {
        let mut moves = false;
        for window in &mut self.windows {
            if window.flight.is_none() {
                continue;
            }
            let before = window.reach();
            if let Some(flight) = &mut window.flight
                && !flight.spring.step(milliseconds)
            {
                window.flight = None;
            }
            self.scene.damage(before, layer::WINDOWS);
            self.scene.damage(window.reach(), layer::WINDOWS);
            moves = true;
        }
        let mut i = 0;
        while i < self.ghosts.len() {
            let ghost = &mut self.ghosts[i];
            let reach = ghost.reach();
            if !ghost.spring.step(milliseconds) || ghost.alpha() == 0 {
                self.ghosts.remove(i);
            } else {
                i += 1;
            }
            self.scene.damage(reach, layer::WINDOWS);
            moves = true;
        }
        moves
    }

    pub fn read_status(&mut self) {
        let status = Status::read(Some(&self.status));
        if status == self.status {
            return;
        }
        let is_new_minute = status.date != self.status.date;
        if let Some(text) = news(&self.status, &status) {
            self.island.show(None, text, uno::uptime());
        }
        self.status = status;
        self.damage_topbar();
        self.damage_panel();
        if self.guard.door.is_some() {
            self.scene.damage(self.scene.screen(), layer::PANEL);
        }
        if is_new_minute {
            self.damage_taskbar();
            self.damage_cards();
        }
    }

    /// The shapes turn a little now and then, unless a window covers them.
    fn turn_shapes(&mut self, now: u64) {
        let is_covered = self
            .windows
            .iter()
            .any(|window| window.is_visible() && window.fit == Fit::Enlarged);
        if self.backdrop.is_shapes && !is_covered && now % SHAPES_EVERY < STATUS_EVERY {
            self.backdrop.turn = (self.backdrop.turn + 6) % (4096 * 8);
            self.backdrop.redraw_shapes(&self.scheme);
            self.scene.everything();
        }
    }
}
