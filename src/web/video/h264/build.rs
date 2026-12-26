//! Makes the pixels of blocks: a guess, and what is different from it.

use super::frame::Plane;
use super::inter::{self, MOST};
use super::intra::{self, Edge, Near};
use super::motion::Part;
use super::read::{Numbers, Own};
use super::slice::Slice;
use super::transform;
use super::work::{Info, PLACES, Spot, TURNS, Work};

/// Where a small block of a color starts.
fn color_place(plane: &Plane, spot: &Spot, block: usize) -> usize {
    (spot.y * 8 + block / 2 * 4) * plane.width + spot.x * 8 + block % 2 * 4
}

/// Adds the numbers of a block of 4 by 4 pixels.
fn add_small(numbers: &mut [i32], pixels: &mut [u8], stride: usize) {
    let Some(block) = numbers.first_chunk_mut::<16>() else {
        return;
    };
    if block[1..].iter().any(|&number| number != 0) {
        transform::small(block, pixels, stride);
    } else if block[0] != 0 {
        transform::flat(&mut block[0], pixels, stride, 4);
    }
}

fn add_wide(numbers: &mut [i32], pixels: &mut [u8], stride: usize) {
    if let Some(block) = numbers.first_chunk_mut::<64>() {
        transform::wide(block, pixels, stride);
    }
}

impl Work {
    pub fn add_light(&mut self, spot: &Spot, info: &Info, numbers: &mut Numbers) {
        let plane = &mut self.frame.planes[0];
        let (x, y) = (spot.x * 16, spot.y * 16);
        for (block, &(left, top)) in PLACES.iter().enumerate() {
            if info.filled >> (top * 4 + left) & 1 == 0 || info.is_wide && block % 4 != 0 {
                continue;
            }
            let start = (y + top * 4) * plane.width + x + left * 4;
            let (numbers, pixels) = (&mut numbers.light[block * 16..], &mut plane.data[start..]);
            if info.is_wide {
                add_wide(numbers, pixels, plane.width);
            } else {
                add_small(numbers, pixels, plane.width);
            }
        }
    }

    pub fn add_colors(&mut self, spot: &Spot, numbers: &mut Numbers) {
        for (plane, numbers) in self.frame.planes[1..].iter_mut().zip(&mut numbers.colors) {
            for (block, numbers) in numbers.chunks_mut(16).enumerate() {
                let start = color_place(plane, spot, block);
                add_small(numbers, &mut plane.data[start..], plane.width);
            }
        }
    }

    /// Makes a block that stands for itself.
    pub fn build(
        &mut self,
        spot: &Spot,
        info: &Info,
        own: Own,
        is_strict: bool,
        numbers: &mut Numbers,
    ) -> Result<(), &'static str> {
        let is_there = |near: Option<Info>| near.is_some_and(|near| near.is_own || !is_strict);
        let near = Near {
            left: is_there(spot.left),
            top: is_there(spot.top),
            corner: is_there(spot.corner),
            right: is_there(spot.right),
        };
        let can = |mode: u8| match mode {
            0 => near.top,
            1 => near.left,
            2 => true,
            _ => near.left && near.top && near.corner,
        };
        match own {
            Own::Small if info.is_wide => self.own_blocks::<8>(spot, near, numbers),
            Own::Small => self.own_blocks::<4>(spot, near, numbers),
            Own::Large(mode) => {
                if !can(mode) {
                    return Err("a block has nothing around it");
                }
                let plane = &mut self.frame.planes[0];
                let start = (spot.y * plane.width + spot.x) * 16;
                intra::large(mode, &mut plane.data, plane.width, start, 16, near);
                for (block, &(x, y)) in PLACES.iter().enumerate() {
                    let start = start + y * 4 * plane.width + x * 4;
                    let numbers = &mut numbers.light[block * 16..];
                    add_small(numbers, &mut plane.data[start..], plane.width);
                }
            }
        }
        let mode = [2, 1, 0, 3][usize::from(info.color_mode)];
        if !can(mode) {
            return Err("a block has nothing around it");
        }
        for plane in &mut self.frame.planes[1..] {
            let start = color_place(plane, spot, 0);
            intra::large(mode, &mut plane.data, plane.width, start, 8, near);
        }
        self.add_colors(spot, numbers);
        Ok(())
    }

    /// Makes small blocks. Each one can be guessed from the ones before.
    fn own_blocks<const SIZE: usize>(&mut self, spot: &Spot, near: Near, numbers: &mut Numbers) {
        let count = SIZE / 4;
        let plane = &mut self.frame.planes[0];
        for (block, &(x, y)) in PLACES.iter().enumerate().step_by(count * count) {
            let end = x + count;
            let edge = Near {
                left: x > 0 || near.left,
                top: y > 0 || near.top,
                corner: match (x > 0, y > 0) {
                    (true, true) => true,
                    (true, false) => near.top,
                    (false, true) => near.left,
                    (false, false) => near.corner,
                },
                right: match (end < 4, y > 0) {
                    (true, true) => TURNS[y - 1][end] < TURNS[y][x],
                    (true, false) => near.top,
                    (false, true) => false,
                    (false, false) => near.right,
                },
            };
            let mode = self.modes[(spot.y * 4 + y) * 4 * self.width + spot.x * 4 + x];
            let start = (spot.y * 16 + y * 4) * plane.width + spot.x * 16 + x * 4;
            let mut around = Edge::<SIZE>::new(&plane.data, plane.width, start, edge);
            if SIZE == 8 {
                around.soften(edge);
            }
            let pixels = &mut plane.data[start..];
            around.guess(mode as u8, pixels, plane.width);
            let numbers = &mut numbers.light[block * 16..];
            if SIZE == 8 {
                add_wide(numbers, pixels, plane.width);
            } else {
                add_small(numbers, pixels, plane.width);
            }
        }
    }

    /// Copies a block from other pictures.
    pub fn copy(&mut self, slice: &Slice, spot: &Spot) {
        self.copy_part(
            slice,
            spot,
            Part {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
            },
        );
    }

    /// Is the movement the same everywhere in a part?
    fn is_same(&self, spot: &Spot, part: Part) -> bool {
        let stride = self.width * 2;
        let start = (spot.y * 2 + part.y / 2) * stride + spot.x * 2 + part.x / 2;
        let (width, height) = (part.width.div_ceil(2), part.height.div_ceil(2));
        (0..2).all(|list| {
            let choices = &self.frame.choices[list];
            let first = choices[start];
            let mut rows = (0..height).map(|row| &choices[start + row * stride..][..width]);
            if !rows.all(|row| row.iter().all(|&choice| choice == first)) {
                return false;
            }
            let stride = stride * 2;
            let start = (spot.y * 4 + part.y) * stride + spot.x * 4 + part.x;
            let moves = &self.frame.moves[list];
            let first_move = moves[start];
            first < 0
                || (0..part.height).all(|row| {
                    let row = &moves[start + row * stride..][..part.width];
                    row.iter().all(|&value| value == first_move)
                })
        })
    }

    fn copy_part(&mut self, slice: &Slice, spot: &Spot, part: Part) {
        if (part.width, part.height) != (1, 1) && !self.is_same(spot, part) {
            let (mut one, mut two) = (part, part);
            if part.width < part.height {
                one.height /= 2;
                two.height /= 2;
                two.y += one.height;
            } else {
                one.width /= 2;
                two.width /= 2;
                two.x += one.width;
            }
            self.copy_part(slice, spot, one);
            self.copy_part(slice, spot, two);
            return;
        }
        let (x, y) = (spot.x * 4 + part.x, spot.y * 4 + part.y);
        let quarter = y / 2 * 2 * self.width + x / 2;
        let choices = [0, 1].map(|list: usize| self.frame.choices[list][quarter]);
        let moves = [0, 1].map(|list: usize| self.frame.moves[list][y * 4 * self.width + x]);
        for (at, plane) in self.frame.planes.iter_mut().enumerate() {
            let size = if at == 0 { 4 } else { 2 };
            let area = (part.width * size, part.height * size);
            let start = y * size * plane.width + x * size;
            let stride = plane.width;
            let out = &mut plane.data[start..];
            let copy = |list: usize, out: &mut [u8], stride: usize| {
                let from = &slice.choices[list][choices[list] as usize].frame.planes[at];
                let [right, down] = moves[list].map(i32::from);
                // Movements are in quarters of a pixel of the light.
                let place = (x as i32 * 16 + right, y as i32 * 16 + down);
                if at == 0 {
                    inter::light(from, place, out, stride, area);
                } else {
                    inter::color(from, place, out, stride, area);
                }
            };
            if choices.iter().all(|&choice| choice >= 0) {
                let mut other = [0; MOST * MOST];
                copy(0, out, stride);
                copy(1, &mut other, MOST);
                let choices = choices.map(|choice| choice as usize);
                inter::blend(out, stride, &other, area, slice.weights(choices, at));
                continue;
            }
            let list = usize::from(choices[0] < 0);
            copy(list, out, stride);
            if let Some((shift, weight)) = slice.weight(list, choices[list] as usize, at) {
                inter::weigh(out, stride, area, shift, weight);
            }
        }
    }
}
