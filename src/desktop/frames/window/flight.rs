//! The movement of windows that open, close, hide and come back.

use super::{HEADER, Window, shadow_reach};
use crate::look::scene::blit::lerp_area;
use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::motion::Spring;

/// The whole way, for the springs.
const WHOLE: i32 = 4096;
/// Larger windows only fade, because scaling them takes too long.
const LARGE: i64 = 900_000;

/// A way from an area to where a window is, or the other way round.
pub struct Flight {
    pub spring: Spring,
    pub from: Area,
    pub alpha_from: i32,
}

impl Flight {
    fn starting(from: Area, spring: Spring) -> Self {
        let mut spring = spring;
        spring.go_to(WHOLE);
        Self {
            spring,
            from,
            alpha_from: 0,
        }
    }

    /// Opening: from a bit smaller and see-through.
    pub fn open(frame: Area) -> Self {
        Self::starting(smaller(frame), Spring::new(0, 75, 420))
    }

    /// Coming back from the taskbar.
    pub fn from_icon(icon: Area) -> Self {
        Self::starting(icon, Spring::new(0, 90, 500))
    }

    pub fn area(&self, frame: Area) -> Area {
        if is_large(frame) && self.from.width * 2 > frame.width {
            return frame;
        }
        lerp_area(self.from, frame, self.spring.value())
    }

    /// How see-through it is now, 0..=256.
    pub fn alpha(&self) -> u32 {
        let part = self.spring.value().clamp(0, WHOLE);
        let from = self.alpha_from;
        (from + (256 - from) * (part * 2).min(WHOLE) / WHOLE) as u32
    }
}

fn is_large(area: Area) -> bool {
    i64::from(area.width) * i64::from(area.height) > LARGE
}

/// 92 percent, around the same middle.
fn smaller(frame: Area) -> Area {
    let (x, y) = (frame.width / 25, frame.height / 25);
    Area::new(
        frame.x + x,
        frame.y + y,
        frame.width - 2 * x,
        frame.height - 2 * y,
    )
}

/// The pixels of a window as one picture: header and content, without corners.
pub fn snapshot(window: &Window, scheme: &Scheme, is_active: bool) -> Option<Vec<u32>> {
    let (width, height) = (window.content.width, window.content.height + HEADER);
    if width <= 0 || height <= 0 {
        return None;
    }
    let count = width as usize * height as usize;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).ok()?;
    pixels.resize(count, 0);
    let mut canvas = Canvas::new(&mut pixels, width as u32, height as u32);
    let background = if is_active {
        scheme.surface
    } else {
        scheme.container_low
    };
    canvas.fill(Area::new(0, 0, width, HEADER), background);
    canvas.write_left(
        Area::new(16, 0, width - 32, HEADER),
        uno::text::Style::LABEL,
        &window.title,
        scheme.on_surface,
    );
    if let Some(content) = window.pixels() {
        canvas.copy(
            Area::new(0, HEADER, width, window.content.height),
            content,
            width as usize,
        );
    }
    Some(pixels)
}

/// What is left of a window that was closed or hidden, while it goes away.
pub struct Ghost {
    pub picture: Vec<u32>,
    pub size: (i32, i32),
    pub from: Area,
    pub to: Area,
    pub radius: i32,
    pub spring: Spring,
}

impl Ghost {
    /// Closing: quicker than opening, a bit smaller and gone.
    pub fn closing(picture: Vec<u32>, frame: Area, radius: i32) -> Self {
        let to = if is_large(frame) {
            frame
        } else {
            smaller(frame)
        };
        Self::starting(picture, frame, to, radius, Spring::new(0, 100, 900))
    }

    /// Hiding: toward the icon in the taskbar.
    pub fn hiding(picture: Vec<u32>, frame: Area, icon: Area, radius: i32) -> Self {
        Self::starting(picture, frame, icon, radius, Spring::new(0, 90, 500))
    }

    fn starting(picture: Vec<u32>, from: Area, to: Area, radius: i32, mut spring: Spring) -> Self {
        spring.go_to(WHOLE);
        Self {
            picture,
            size: (from.width, from.height),
            from,
            to,
            radius,
            spring,
        }
    }

    pub fn area(&self) -> Area {
        lerp_area(self.from, self.to, self.spring.value().min(WHOLE))
    }

    pub fn alpha(&self) -> u32 {
        (256 - self.spring.value().clamp(0, WHOLE) / 16) as u32
    }

    pub fn reach(&self) -> Area {
        shadow_reach(self.from).around(&shadow_reach(self.to))
    }
}
