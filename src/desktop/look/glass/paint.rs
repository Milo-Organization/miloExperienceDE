//! Makes the pixels of a pane from the blurred background and the lens map.

use super::blur::{ONES, parts, spread};
use super::lens::{Map, Point};
use super::{GlassStyle, Ready};
use uno::drawing::Area;

/// A pattern of small steps, which hides bands in soft colors.
const DITHER: [[u64; 4]; 4] = [[0, 2, 0, 2], [3, 1, 3, 1], [0, 2, 0, 2], [3, 1, 3, 1]];

/// The most light that the edge of a dark and of a light pane adds, of 256.
const PEAK_DARK: u32 = 115; // 0.45
const PEAK_PALE: u32 = 56; // 0.22

/// What the tint and the light do to every pixel.
struct Finish {
    /// The tint, already multiplied by its share.
    tint: u64,
    rest: u64,
    light: (u32, u32, u32),
    /// Only light panes get darker edges.
    is_pale: bool,
}

/// Light and shade of one pixel.
#[derive(Clone, Copy)]
struct Shine {
    light: u32,
    shade: u32,
    /// How clear the glass is here, 0..=32. The tint gets thinner with it.
    clear: u32,
}

impl Finish {
    fn new(style: &GlassStyle) -> Self {
        let (red, green, blue) = channels(style.tint);
        let alpha = style.tint_alpha.min(256);
        let light = channels(style.light);
        Self {
            tint: spread(red, green, blue) * u64::from(4 * alpha),
            rest: u64::from(256 - alpha),
            light: (light.0 * 4, light.1 * 4, light.2 * 4),
            is_pale: 54 * red + 183 * green + 19 * blue > 140 * 256,
        }
    }

    /// A pixel from the blurred color behind it.
    fn pixel(&self, behind: u64, shine: Shine, dither: u64) -> u32 {
        let mut color = ((behind * self.rest + self.tint) >> 8) & (0x3FF * ONES);
        if shine.clear > 0 {
            // Up to a quarter of the tint goes away at the rim.
            let thin = u64::from(shine.clear * 2);
            color = ((color * (256 - thin) + behind * thin) >> 8) & (0x3FF * ONES);
        }
        if self.is_pale && shine.shade > 0 {
            color = ((color * u64::from(256 - shine.shade.min(256))) >> 8) & (0x3FF * ONES);
        }
        if shine.light > 0 {
            let (red, green, blue) = parts(color);
            let add = |value: u32, light: u32| (value + ((light * shine.light) >> 8)).min(1020);
            color = spread(
                add(red, self.light.0),
                add(green, self.light.1),
                add(blue, self.light.2),
            );
        }
        color += dither * ONES;
        let (red, green, blue) = parts(color);
        (red >> 2).min(255) << 16 | (green >> 2).min(255) << 8 | (blue >> 2).min(255)
    }
}

fn channels(color: u32) -> (u32, u32, u32) {
    (color >> 16 & 0xFF, color >> 8 & 0xFF, color & 0xFF)
}

/// Mixes two pixels. With 256, only the second one is left.
fn mix(one: u32, two: u32, amount: u32) -> u32 {
    let rest = 256 - amount;
    let outer = ((one & 0x00FF_00FF) * rest + (two & 0x00FF_00FF) * amount) >> 8;
    let green = ((one & 0x0000_FF00) * rest + (two & 0x0000_FF00) * amount) >> 8;
    (outer & 0x00FF_00FF) | (green & 0x0000_FF00)
}

/// A place in the small picture, in 32nds of a cell: the cell before it, the
/// one after it, and how far it is between them.
fn between(place: i32, count: usize) -> (usize, usize, u64) {
    let place = place.clamp(0, (count as i32 - 1) * 32);
    let before = (place >> 5) as usize;
    (before, (before + 1).min(count - 1), (place & 31) as u64)
}

pub struct Painter<'a> {
    pub ready: &'a Ready,
    /// The pane, with the sides that are no edges pushed far out.
    pub shape: Area,
    pub map: &'a Map,
    pub small: &'a [u64],
    pub clear: &'a [u64],
    pub under: &'a [u32],
    pub line: &'a mut [u64],
    pub alpha: u32,
}

impl Painter<'_> {
    pub fn paint(mut self, pixels: &mut [u32], stride: usize, style: &GlassStyle, area: Area) {
        let finish = Finish::new(style);
        let (shape, size) = (self.shape, self.map.size());
        // The columns near the left and the right edge.
        let left_end = shape.x + size.min((shape.width + 1) / 2);
        let right_start = (shape.right() - size).max(left_end);
        for y in area.y..area.bottom() {
            let (from_top, from_bottom) = (y - shape.y, shape.bottom() - 1 - y);
            let is_low = from_bottom < from_top;
            let depth_y = from_top.min(from_bottom);
            let row = &mut pixels[y as usize * stride..][..self.ready.screen.0 as usize];
            let sides = [
                (area.x, area.right().min(left_end), false),
                (area.x.max(right_start), area.right(), true),
            ];
            for (start, end, is_right) in sides {
                for x in start..end {
                    let depth_x = if is_right {
                        shape.right() - 1 - x
                    } else {
                        x - shape.x
                    };
                    let point = if depth_y < size {
                        self.map.corner(depth_x, depth_y)
                    } else {
                        // A side edge is the top edge, turned.
                        let edge = self.map.edge(depth_x);
                        Point {
                            x: edge.y,
                            y: 0,
                            ..edge
                        }
                    };
                    self.edge_pixel(
                        &mut row[x as usize],
                        (x, y),
                        point,
                        (is_right, is_low),
                        &finish,
                    );
                }
            }
            let start = area.x.max(left_end);
            let end = area.right().min(right_start);
            if start < end {
                let point = (depth_y < size).then(|| self.map.edge(depth_y));
                self.middle(
                    &mut row[start as usize..end as usize],
                    start,
                    y,
                    point,
                    is_low,
                    &finish,
                );
            }
        }
    }

    /// The place in the small picture that a pixel shows, moved by eighths of
    /// pixels.
    fn place(&self, x: i32, y: i32, move_x: i32, move_y: i32) -> (i32, i32) {
        // The middle of the first cell is 2 pixels in, and the middle of a
        // pixel is half of one in.
        (
            (x - self.ready.grid.0) * 8 - 12 + move_x,
            (y - self.ready.grid.1) * 8 - 12 + move_y,
        )
    }

    /// What was under the pane.
    fn under(&self, x: i32, y: i32) -> u32 {
        let seen = self.ready.seen;
        self.under[((y - seen.y) * seen.width + (x - seen.x)) as usize]
    }

    /// How near a pixel is to the top left or the bottom right corner, along
    /// the edge: 256 there, and nearly nothing at the two other corners.
    fn along(&self, x: i32, y: i32) -> u32 {
        let pane = self.ready.pane;
        let part = |place: i32, length: i32| (place * 256 / (length - 1).max(1)).clamp(0, 256);
        let across = part(x - pane.x, pane.width);
        let down = part(y - pane.y, pane.height);
        let near = 256 - across.abs_diff(down);
        (near * near / 256).max(8)
    }

    /// The light of a pixel that catches `caught` of it.
    fn light(&self, caught: u32, x: i32, y: i32, is_pale: bool) -> u32 {
        if caught == 0 {
            return 0;
        }
        let peak = if is_pale { PEAK_PALE } else { PEAK_DARK };
        (((caught * peak) >> 8) * self.along(x, y)) >> 8
    }

    fn edge_pixel(
        &self,
        to: &mut u32,
        (x, y): (i32, i32),
        point: Point,
        (is_right, is_low): (bool, bool),
        finish: &Finish,
    ) {
        let cover = (u32::from(point.cover) * self.alpha) >> 8;
        if cover == 0 {
            *to = self.under(x, y);
            return;
        }
        let turn = |value: i16, is_turned: bool| {
            if is_turned {
                -i32::from(value)
            } else {
                i32::from(value)
            }
        };
        let (place_x, place_y) = self.place(x, y, turn(point.x, is_right), turn(point.y, is_low));
        let columns = self.ready.columns;
        let (left, right, part_x) = between(place_x, columns);
        let (top, bottom, part_y) = between(place_y, self.ready.rows);
        let read = |small: &[u64]| {
            let at = |x: usize, y: usize| small[y * columns + x];
            let above = at(left, top) * (32 - part_x) + at(right, top) * part_x;
            let below = at(left, bottom) * (32 - part_x) + at(right, bottom) * part_x;
            let sum = above * (32 - part_y) + below * part_y + 512 * ONES;
            (sum >> 10) & (0x3FF * ONES)
        };
        let mut behind = read(self.small);
        if point.clear > 0 {
            let part = u64::from(point.clear);
            behind = ((behind * (32 - part) + read(self.clear) * part) >> 5) & (0x3FF * ONES);
        }
        let (caught, shade) = if is_right != is_low {
            (point.other_light, point.other_shade)
        } else {
            (point.light, point.shade)
        };
        let shine = Shine {
            light: self.light(u32::from(caught), x, y, finish.is_pale),
            shade: u32::from(shade),
            clear: u32::from(point.clear),
        };
        let color = finish.pixel(behind, shine, DITHER[(y & 3) as usize][(x & 3) as usize]);
        *to = if cover >= 256 {
            color
        } else {
            mix(self.under(x, y), color, cover)
        };
    }

    /// The part of a row between the sides, where all pixels bend the same way,
    /// so the rows of the small picture only have to be mixed once.
    fn middle(
        &mut self,
        row: &mut [u32],
        start: i32,
        y: i32,
        point: Option<Point>,
        is_low: bool,
        finish: &Finish,
    ) {
        let move_y = point.map_or(0, |p| {
            if is_low {
                -i32::from(p.y)
            } else {
                i32::from(p.y)
            }
        });
        // On the top and bottom edges, both halves face the light the same way.
        let (caught, shade) = point.map_or((0, 0), |p| (u32::from(p.light), u32::from(p.shade)));
        let columns = self.ready.columns;
        let (first_x, place_y) = self.place(start, y, 0, move_y);
        let (top, bottom, part_y) = between(place_y, self.ready.rows);
        let count = row.len() as i32;
        let (from, ..) = between(first_x, columns);
        let (_, to, _) = between(first_x + (count - 1) * 8, columns);
        let above = &self.small[top * columns + from..=top * columns + to];
        let below = &self.small[bottom * columns + from..=bottom * columns + to];
        for ((mixed, &above), &below) in self.line[from..=to].iter_mut().zip(above).zip(below) {
            *mixed = above * (32 - part_y) + below * part_y;
        }
        let thinned = point.map_or(0, |p| u32::from(p.clear));
        let clear = u64::from(thinned);
        if clear > 0 {
            let above = &self.clear[top * columns + from..=top * columns + to];
            let below = &self.clear[bottom * columns + from..=bottom * columns + to];
            for ((mixed, &above), &below) in self.line[from..=to].iter_mut().zip(above).zip(below) {
                let sharp = above * (32 - part_y) + below * part_y;
                // Back to 5 bits after the point, so that the lanes do not
                // run into each other.
                let one = (*mixed >> 5) & (0x7FFF * ONES);
                let two = (sharp >> 5) & (0x7FFF * ONES);
                *mixed = one * (32 - clear) + two * clear;
            }
        }
        let dither = DITHER[(y & 3) as usize];
        let seen = self.ready.seen;
        let first = ((y - seen.y) * seen.width + (start - seen.x)) as usize;
        let under = &self.under[first..];
        let line = &*self.line;
        for (i, (pixel, &under)) in row.iter_mut().zip(under).enumerate() {
            let (left, right, part_x) = between(first_x + i as i32 * 8, columns);
            let sum = line[left] * (32 - part_x) + line[right] * part_x + 512 * ONES;
            let behind = (sum >> 10) & (0x3FF * ONES);
            let x = start + i as i32;
            let shine = Shine {
                light: self.light(caught, x, y, finish.is_pale),
                shade,
                clear: thinned,
            };
            let color = finish.pixel(behind, shine, dither[(x as usize) & 3]);
            *pixel = if self.alpha >= 256 {
                color
            } else {
                mix(under, color, self.alpha)
            };
        }
    }
}
