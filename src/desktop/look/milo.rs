//! Milo, the dog that this system is named after, on a square with round corners.
//! He is the sign of the system, on the taskbar and in the panels.

use crate::picture::{Picture, jpeg};
use crate::scale;
use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas, mix};
use uno::sync::Mutex;

/// Milo, and below him the same size again: white where he is, black around him.
const FILE: &[u8] = include_bytes!("../../../pictures/milo.jpg");
/// How many sizes and colors are kept. Hovering goes through a few of them.
const MOST: usize = 12;

/// Milo at one size, on one color.
struct Ready {
    side: i32,
    color: u32,
    picture: Picture,
}

struct Milo {
    /// His picture, and how much of each pixel is him.
    parts: Option<(Picture, Picture)>,
    ready: Vec<Ready>,
}

static MILO: Mutex<Milo> = Mutex::new(Milo {
    parts: None,
    ready: Vec::new(),
});

/// Cuts the file into its two halves.
fn parts() -> Option<(Picture, Picture)> {
    let both = jpeg::decode(FILE).ok()?;
    let half = (both.width * both.height / 2) as usize;
    let part = |pixels: &[u32]| Picture {
        width: both.width,
        height: both.height / 2,
        pixels: pixels.to_vec(),
    };
    let (above, below) = both.pixels.split_at_checked(half)?;
    Some((part(above), part(below)))
}

impl Milo {
    fn picture(&mut self, side: i32, color: u32) -> Option<&Picture> {
        let is_it = |one: &Ready| one.side == side && one.color == color;
        if let Some(at) = self.ready.iter().position(is_it) {
            return Some(&self.ready[at].picture);
        }
        if self.parts.is_none() {
            self.parts = parts();
        }
        let (milo, share) = self.parts.as_ref()?;
        let mut picture = scale::cover(milo, side as u32, side as u32);
        let share = scale::cover(share, side as u32, side as u32);
        for (pixel, share) in picture.pixels.iter_mut().zip(&share.pixels) {
            // From 0..=255 to 0..=256.
            let share = share & 0xFF;
            *pixel = mix(color, *pixel, share + (share >> 7));
        }
        if self.ready.len() >= MOST {
            self.ready.remove(0);
        }
        self.ready.push(Ready {
            side,
            color,
            picture,
        });
        self.ready.last().map(|one| &one.picture)
    }
}

/// Draws Milo into the middle of an area, `side` pixels wide and high.
pub fn draw(canvas: &mut Canvas, area: Area, side: i32, scheme: &Scheme) {
    let side = side.clamp(1, 512);
    let place = Area::new(
        area.x + (area.width - side) / 2,
        area.y + (area.height - side) / 2,
        side,
        side,
    );
    let color = scheme.primary;
    let mut milo = MILO.lock();
    match milo.picture(side, color) {
        Some(picture) if !picture.pixels.is_empty() => {
            canvas.copy_round(place, side * 3 / 10, &picture.pixels, side as usize, 256);
        }
        _ => canvas.round(place, side * 3 / 10, color, 256),
    }
}
