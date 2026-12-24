//! What has to be drawn again, and the panes of glass.
//!
//! The screen is made in layers from the back to the front. A change says in
//! which layer it was, so that glass only gets prepared again when something
//! below it changed.

use crate::glass::{self, Glass, GlassStyle};
use alloc::vec;
use alloc::vec::Vec;
use uno::drawing::Area;

#[path = "scene/blit.rs"]
pub mod blit;
#[path = "scene/compose.rs"]
mod compose;

/// The layers, from the back.
pub mod layer {
    pub const WALLPAPER: u8 = 0;
    pub const CARDS: u8 = 1;
    pub const WINDOWS: u8 = 2;
    pub const TOPBAR: u8 = 3;
    pub const TASKBAR: u8 = 4;
    pub const PANEL: u8 = 5;
    pub const SWITCHER: u8 = 6;
    pub const QUESTION: u8 = 7;
    pub const POINTER: u8 = 8;
}

/// A pane of glass and whether it has to read what is behind it again.
pub struct Pane {
    pub glass: Glass,
    pub is_stale: bool,
    /// Where it was prepared last.
    pub area: Area,
}

impl Pane {
    fn new() -> Self {
        Self {
            glass: Glass::new(),
            is_stale: true,
            area: Area::default(),
        }
    }
}

pub struct Scene {
    /// The whole screen, as it was shown last.
    pub pixels: Vec<u32>,
    pub size: (i32, i32),
    damage: Vec<(Area, u8)>,
    pub taskbar: Pane,
    pub panel: Pane,
    pub switcher: Pane,
    pub topbar: Pane,
    pub preview: Pane,
    /// Room for what a fading pane is mixed with.
    pub spare: (Vec<u32>, Vec<u32>),
}

impl Scene {
    pub fn new(size: (i32, i32)) -> Self {
        Self {
            pixels: vec![0; size.0 as usize * size.1 as usize],
            size,
            damage: vec![(Area::new(0, 0, size.0, size.1), layer::WALLPAPER)],
            taskbar: Pane::new(),
            panel: Pane::new(),
            switcher: Pane::new(),
            topbar: Pane::new(),
            preview: Pane::new(),
            spare: (Vec::new(), Vec::new()),
        }
    }

    pub fn screen(&self) -> Area {
        Area::new(0, 0, self.size.0, self.size.1)
    }

    /// Something in this area of a layer is new.
    pub fn damage(&mut self, area: Area, layer: u8) {
        let area = area.overlap(&self.screen());
        if area.is_empty() {
            return;
        }
        // Many small changes would take longer to sort out than to draw.
        if self.damage.len() >= 256 {
            let all = self.damage.iter().fold((area, layer), |sum, other| {
                (sum.0.around(&other.0), sum.1.min(other.1))
            });
            self.damage.clear();
            self.damage.push(all);
        } else {
            self.damage.push((area, layer));
        }
    }

    pub fn everything(&mut self) {
        self.damage(self.screen(), layer::WALLPAPER);
    }

    /// The parts to draw, none of which overlap. Panes that have to be prepared
    /// again get all of what they read into one part.
    pub fn parts(&mut self, panes: &[(u8, Area, GlassStyle)]) -> Vec<Area> {
        let screen = self.screen();
        let mut damage = core::mem::take(&mut self.damage);
        // From the back, so that a lower pane is settled first.
        for &(number, area, style) in panes {
            let read = glass::needed(area, &style).overlap(&screen);
            let changed_below = damage
                .iter()
                .any(|&(other, layer)| layer < number && !other.overlap(&read).is_empty());
            let pane = self.pane(number);
            pane.is_stale |= changed_below || pane.area != area;
            if pane.is_stale {
                pane.area = area;
                // The top layer, so that this alone does not count as a change.
                damage.push((read, layer::POINTER));
            }
        }
        let mut parts: Vec<Area> = Vec::new();
        for (area, _) in damage {
            let mut area = area;
            // Drawing something twice takes longer than a few pixels more.
            loop {
                let found = parts
                    .iter()
                    .position(|other| !other.overlap(&area).is_empty());
                match found {
                    Some(place) => area = area.around(&parts.swap_remove(place)),
                    None => break,
                }
            }
            if !area.is_empty() {
                parts.push(area);
            }
        }
        if parts.len() > 16 {
            let all = parts.drain(..);
            parts = vec![all.fold(Area::default(), |sum, area| sum.around(&area))];
        }
        parts
    }

    fn pane(&mut self, number: u8) -> &mut Pane {
        match number {
            layer::TASKBAR => &mut self.taskbar,
            layer::PANEL => &mut self.panel,
            layer::TOPBAR => &mut self.topbar,
            _ => &mut self.switcher,
        }
    }
}
