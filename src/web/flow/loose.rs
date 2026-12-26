//! Boxes that are not where they would be, but at a place in another box.

use super::boxes::BoxId;
use super::{Content, Flow, Fragment, Loose, Space};
use crate::css::style::Position;

impl Flow<'_> {
    pub(super) fn is_fixed(&self, id: BoxId) -> bool {
        self.style(id).position == Position::Fixed
    }

    /// Gives boxes in a finished one their place.
    pub(super) fn settle(&mut self, fragment: &mut Fragment) {
        let is_moved = self.style(fragment.of).is_moved();
        let [top, right, bottom, left] = fragment.border;
        let area = (
            left,
            top,
            (fragment.width - left - right).max(0),
            (fragment.height - top - bottom).max(0),
        );
        let mut content = Content::default();
        let mut waiting = core::mem::take(&mut fragment.loose);
        waiting.reverse();
        while let Some(loose) = waiting.pop() {
            if self.is_fixed(loose.id) && !is_moved {
                fragment.loose.push(loose);
                continue;
            }
            self.put_loose(loose, area, &mut content);
            waiting.append(&mut content.loose);
        }
        fragment.pieces.append(&mut content.pieces);
    }

    /// Finds the place of one box in an area, which is left, top, width and height.
    pub(super) fn put_loose(&mut self, loose: Loose, area: (i32, i32, i32, i32), to: &mut Content) {
        let id = loose.id;
        let style = self.style(id);
        let (left_edge, top_edge, width, height) = area;
        let margins = self.margins(id, width);
        let [top, bottom] = [0, 2].map(|side| style.inset[side].get(Some(height)));
        let [right, left] = [1, 3].map(|side| style.inset[side].get(Some(width)));
        let mut force = (None, None);
        let turns = style.text.is_right_to_left;
        let is_box = !matches!(self.boxes[id].kind, super::Kind::Thing(_));
        if let (Some(left), Some(right)) = (left, right)
            && style.width.is_auto()
            && is_box
        {
            force.0 = Some((width - left - right - margins[1] - margins[3]).max(0));
        }
        if let (Some(top), Some(bottom)) = (top, bottom)
            && style.height.is_auto()
            && is_box
        {
            force.1 = Some((height - top - bottom - margins[0] - margins[2]).max(0));
        }
        let taken = match (left, right) {
            (None, None) if turns => (left_edge + width - loose.x).clamp(0, width),
            (None, None) => (loose.x - left_edge).clamp(0, width),
            _ => left.unwrap_or(0) + right.unwrap_or(0),
        };
        let mut space = Space::fit((width - taken).max(0), Some(height));
        if !matches!(style.width, crate::css::values::Length::Auto) {
            space.width = width;
        }
        // The limits still count for sizes that come from both sides.
        if let Some(wanted) = force.0 {
            space.width = wanted + margins[1] + margins[3];
            space.is_fit = false;
            force.0 = None;
        }
        let fragment = self.layout(id, space.forced(force.0, force.1));
        let place = |start: Option<i32>,
                     end: Option<i32>,
                     size: i32,
                     room: i32,
                     usual: i32,
                     sides: (usize, usize)| {
            let (before, after) = (margins[sides.0], margins[sides.1]);
            match (start, end) {
                (Some(start), Some(end)) => {
                    let free = room - start - end - size - before - after;
                    let is_auto = |side: usize| style.margin[side].is_auto();
                    start
                        + before
                        + match (is_auto(sides.0), is_auto(sides.1)) {
                            (true, true) => (free / 2).max(0),
                            (true, false) => free.max(0),
                            _ => 0,
                        }
                }
                (Some(start), None) => start + before,
                (None, Some(end)) => room - end - after - size,
                (None, None) => usual + before,
            }
        };
        // Without rules it ends where text would start.
        let usual = if turns {
            fragment.width + margins[1] + margins[3]
        } else {
            0
        };
        let x = place(
            left,
            right,
            fragment.width,
            width,
            loose.x - left_edge - usual,
            (3, 1),
        );
        let y = place(
            top,
            bottom,
            fragment.height,
            height,
            loose.y - top_edge,
            (0, 2),
        );
        let shift = self.shift(id, (fragment.width, fragment.height), (width, Some(height)));
        to.put(left_edge + x, top_edge + y, shift, fragment);
    }
}
