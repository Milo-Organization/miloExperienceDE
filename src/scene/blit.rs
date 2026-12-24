//! Copies pictures at another size, with round corners and see-through.

use uno::drawing::{Area, Corners, coverage};

/// Between two areas, where `part` goes from 0 (`from`) to 4096 (`to`). It can
/// also go a bit further, for springs that swing past.
pub fn lerp_area(from: Area, to: Area, part: i32) -> Area {
    let part = i64::from(part.clamp(-1024, 5120));
    let mix = |a: i32, b: i32| (i64::from(a) + (i64::from(b) - i64::from(a)) * part / 4096) as i32;
    Area::new(
        mix(from.x, to.x),
        mix(from.y, to.y),
        mix(from.width, to.width).max(1),
        mix(from.height, to.height).max(1),
    )
}

/// A target for `scaled`: the pixels of the screen and how wide a row is.
pub struct Target<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub height: i32,
    pub clip: Area,
}

/// Mixes two pixels, `alpha` 0..=256 of the second one.
pub fn blend(below: u32, above: u32, alpha: u32) -> u32 {
    let rest = 256 - alpha;
    let red_blue = (below & 0x00FF_00FF) * rest + (above & 0x00FF_00FF) * alpha;
    let green = (below & 0x0000_FF00) * rest + (above & 0x0000_FF00) * alpha;
    (red_blue >> 8 & 0x00FF_00FF) | (green >> 8 & 0x0000_FF00)
}

impl Target<'_> {
    /// Draws all of `picture`, which is `size` pixels, into `area`. Nearest
    /// pixels, which is fine while things move.
    pub fn scaled(
        &mut self,
        area: Area,
        picture: &[u32],
        size: (i32, i32),
        radius: i32,
        alpha: u32,
    ) {
        let alpha = alpha.min(256);
        let screen = Area::new(0, 0, self.width, self.height);
        let visible = area.overlap(&self.clip).overlap(&screen);
        if visible.is_empty() || alpha == 0 || size.0 <= 0 || size.1 <= 0 {
            return;
        }
        let (from_width, from_height) = (size.0 as usize, size.1 as usize);
        if picture.len() < from_width * from_height {
            return;
        }
        // In 1/65536 of a source pixel.
        let step_x = (i64::from(size.0) << 16) / i64::from(area.width);
        let step_y = (i64::from(size.1) << 16) / i64::from(area.height);
        let corners = Corners::from(radius);
        let radius = radius.max(0);
        for y in visible.y..visible.bottom() {
            let row_in = (i64::from(y - area.y) * step_y + step_y / 2) >> 16;
            let row_in = (row_in as usize).min(from_height - 1);
            let source = &picture[row_in * from_width..][..from_width];
            let start = y as usize * self.width as usize;
            let row =
                &mut self.pixels[start + visible.x as usize..start + visible.right() as usize];
            let near_edge = y < area.y + radius || y >= area.bottom() - radius;
            let mut at = i64::from(visible.x - area.x) * step_x + step_x / 2;
            for (x, pixel) in (visible.x..).zip(row) {
                let value = source[((at >> 16) as usize).min(from_width - 1)];
                at += step_x;
                let mut cover = alpha;
                if near_edge && (x < area.x + radius || x >= area.right() - radius) {
                    cover = (cover * coverage(&area, &corners, x, y)) >> 8;
                }
                if cover >= 256 {
                    *pixel = value;
                } else {
                    *pixel = blend(*pixel, value, cover);
                }
            }
        }
    }
}
