//! Alt and Tab: a glass row of small pictures of the windows.

use crate::frames::window::Window;
use crate::look::scene::blit::Target;
use crate::panels::apps;
use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::text::Style;

/// The room around the cards, and between them.
const MARGIN: i32 = 20;
const GAP: i32 = 12;
/// The space below a picture for the name.
const NAME: i32 = 30;
const INNER: i32 = 10;

struct Thumb {
    pixels: Vec<u32>,
    size: (i32, i32),
}

pub struct Switcher {
    /// The windows, the one used last first.
    pub ids: Vec<u64>,
    pub chosen: usize,
    thumbs: Vec<Thumb>,
    /// The size of one card.
    card: (i32, i32),
    columns: i32,
    rows: i32,
}

/// A small copy, where each pixel is the average of four places of its area.
fn shrink(from: &[u32], size: (i32, i32), room: (i32, i32)) -> Thumb {
    let (width, height) = size;
    // Never bigger than the window itself.
    let scale = (room.0 * 4096 / width.max(1))
        .min(room.1 * 4096 / height.max(1))
        .min(4096);
    let small = (
        (width * scale / 4096).max(1),
        (height * scale / 4096).max(1),
    );
    let mut pixels = Vec::new();
    let count = small.0 as usize * small.1 as usize;
    if pixels.try_reserve_exact(count).is_ok() {
        for y in 0..small.1 {
            for x in 0..small.0 {
                let (mut red_blue, mut green) = (0, 0);
                for (dx, dy) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
                    let column = i64::from(4 * x + dx) * i64::from(width) / i64::from(4 * small.0);
                    let row = i64::from(4 * y + dy) * i64::from(height) / i64::from(4 * small.1);
                    let at = row as usize * width as usize + column as usize;
                    let pixel = from.get(at).copied().unwrap_or(0);
                    red_blue += pixel & 0x00FF_00FF;
                    green += pixel & 0x0000_FF00;
                }
                pixels.push((red_blue >> 2 & 0x00FF_00FF) | (green >> 2 & 0x0000_FF00));
            }
        }
    }
    Thumb {
        pixels,
        size: small,
    }
}

impl Switcher {
    /// `windows` are all of them, in the order that they are offered.
    pub fn new(windows: &[&Window], screen: (i32, i32)) -> Self {
        let count = windows.len().max(1) as i32;
        let room = (screen.0 - 64 - 2 * MARGIN, screen.1 - 160 - 2 * MARGIN);
        // The biggest cards that all fit.
        let mut card = (220, 180);
        let (mut columns, mut rows);
        loop {
            columns = ((room.0 + GAP) / (card.0 + GAP)).clamp(1, count);
            rows = (count + columns - 1) / columns;
            if rows * (card.1 + GAP) - GAP <= room.1 || card.0 <= 60 {
                break;
            }
            card = (card.0 - 10, card.1 - 8);
        }
        let picture = (card.0 - 2 * INNER, card.1 - NAME - INNER);
        let thumbs = windows
            .iter()
            .map(|window| match window.pixels() {
                Some(pixels) => shrink(
                    pixels,
                    (window.content.width, window.content.height),
                    picture,
                ),
                None => Thumb {
                    pixels: Vec::new(),
                    size: (0, 0),
                },
            })
            .collect();
        Self {
            ids: windows.iter().map(|window| window.id).collect(),
            chosen: 0,
            thumbs,
            card,
            columns,
            rows,
        }
    }

    pub fn area(&self, screen: (i32, i32)) -> Area {
        let width = self.columns * (self.card.0 + GAP) - GAP + 2 * MARGIN;
        let height = self.rows * (self.card.1 + GAP) - GAP + 2 * MARGIN;
        Area::new(
            (screen.0 - width) / 2,
            (screen.1 - height) / 2,
            width,
            height,
        )
    }

    pub fn card_area(&self, screen: (i32, i32), place: usize) -> Area {
        let area = self.area(screen);
        let (column, row) = (place as i32 % self.columns, place as i32 / self.columns);
        Area::new(
            area.x + MARGIN + column * (self.card.0 + GAP),
            area.y + MARGIN + row * (self.card.1 + GAP),
            self.card.0,
            self.card.1,
        )
    }

    /// The card at a place on the screen.
    pub fn at(&self, screen: (i32, i32), x: i32, y: i32) -> Option<usize> {
        (0..self.ids.len()).find(|&i| self.card_area(screen, i).contains(x, y))
    }

    /// Draws what is on the glass.
    pub fn draw(
        &self,
        pixels: &mut [u32],
        screen: (i32, i32),
        clip: Area,
        scheme: &Scheme,
        windows: &[Window],
    ) {
        for (i, (&id, thumb)) in self.ids.iter().zip(&self.thumbs).enumerate() {
            let card = self.card_area(screen, i);
            if card.overlap(&clip).is_empty() {
                continue;
            }
            let Some(window) = windows.iter().find(|window| window.id == id) else {
                continue;
            };
            let mut canvas = Canvas::new(pixels, screen.0 as u32, screen.1 as u32);
            canvas.clip = clip;
            let is_chosen = i == self.chosen;
            if is_chosen {
                canvas.round(card, 20, scheme.secondary_container, 256);
                canvas.round_line(card, 20, 2, scheme.primary, 256);
            }
            let app = &apps::ALL[window.app.min(apps::ALL.len() - 1)];
            let (fill, on) = scheme.accent(app.accent);
            let name = Area::new(
                card.x + INNER,
                card.bottom() - NAME - 2,
                card.width - 2 * INNER,
                NAME,
            );
            if card.width >= 110 {
                let badge = Area::new(name.x, name.y + 5, 20, 20);
                canvas.round(badge, 7, fill, 256);
                canvas.icon(badge, 13, app.icon_filled, on);
                let text = Area::new(name.x + 26, name.y, name.width - 26, name.height);
                let color = if is_chosen {
                    scheme.on_secondary_container
                } else {
                    scheme.on_surface
                };
                canvas.write_left(text, Style::SMALL, &window.title, color);
            } else {
                canvas.icon(name, 18, app.icon_filled, fill);
            }
            let room = Area::new(
                card.x + INNER,
                card.y + INNER,
                card.width - 2 * INNER,
                card.height - NAME - INNER,
            );
            let area = Area::new(
                room.x + (room.width - thumb.size.0) / 2,
                room.y + (room.height - thumb.size.1) / 2,
                thumb.size.0,
                thumb.size.1,
            );
            if thumb.size.0 > 0 && !thumb.pixels.is_empty() {
                canvas.shadow(area, 8, 10, 3, 0, 70);
                Target {
                    pixels,
                    width: screen.0,
                    height: screen.1,
                    clip,
                }
                .scaled(area, &thumb.pixels, thumb.size, 8, 256);
            }
        }
    }
}
