//! Boxes below each other.

use super::boxes::{BoxId, Kind};
use super::floats::Floats;
use super::{Content, Flow, Loose, Margin, Space};
use crate::css::style::{Side, Style, TextAlign};

impl Flow<'_> {
    /// Puts boxes below each other. `joins` is whether the margin of the first one
    /// is part of the one above the box around.
    pub(super) fn blocks(
        &mut self,
        around: &Style,
        children: &[BoxId],
        room: (i32, Option<i32>),
        floats: &mut Floats,
        origin: (i32, i32),
        joins: bool,
    ) -> Content {
        let mut content = Content {
            is_empty: true,
            ..Content::default()
        };
        let (width, height) = room;
        let mut y = 0;
        let mut waiting = Margin::default();
        let mut is_top = joins;
        for &child in children {
            let style = self.style(child);
            let next = if is_top { y } else { y + waiting.size() };
            if style.is_loose() {
                let is_right = around.text.is_right_to_left;
                content.loose.push(Loose {
                    id: child,
                    x: if is_right { width } else { 0 },
                    y: next,
                });
                continue;
            }
            if style.float != Side::None {
                self.float(child, room, next, floats, origin, &mut content);
                continue;
            }
            let joined = waiting.with(self.top_margin(child, width));
            let mut top = if is_top { y } else { y + joined.size() };
            let mut is_below = false;
            if style.clear != Side::None {
                let below = floats.below(style.clear) - origin.1;
                if below > top {
                    (top, is_top, is_below) = (below, false, true);
                }
            }
            let margins = self.margins(child, width);
            let mut space = Space::new(width, height);
            let (x, fragment) = if self.is_separate(child) {
                // This one goes next to everything that floats.
                let mut sides = (0, width);
                let fragment = loop {
                    if !floats.is_empty() {
                        let around = (origin.0, origin.0 + width);
                        let (left, right) = floats.room(origin.1 + top, 1, around);
                        sides = (left - origin.0, right - origin.0);
                    }
                    space.width = if style.width.has_percent() {
                        width
                    } else {
                        sides.1 - sides.0
                    };
                    let fragment = self.layout(child, space);
                    let needed = fragment.width + margins[1] + margins[3];
                    match floats.next(origin.1 + top) {
                        Some(next) if needed > sides.1 - sides.0 => top = next - origin.1,
                        _ => break fragment,
                    }
                };
                let free = sides.1 - sides.0 - fragment.width;
                (
                    sides.0 + self.across(child, around, margins, free),
                    fragment,
                )
            } else {
                space.is_shared = true;
                let own = self.width_of(child, space);
                let x = self.across(child, around, margins, width - own);
                let place = (origin.0 + x, origin.1 + top);
                (x, self.layout_in(child, space, floats, place))
            };
            let shift = self.shift(child, (fragment.width, fragment.height), room);
            content.add_baselines(top, fragment.baselines);
            if fragment.is_through && is_below {
                // Even with nothing in it, it takes what is next along.
                (y, waiting) = (top, fragment.end);
            } else if fragment.is_through {
                waiting = joined.with(fragment.end);
            } else {
                y = top + fragment.height;
                waiting = fragment.end;
                is_top = false;
                content.is_empty = false;
            }
            content.put(x, top, shift, fragment);
        }
        content.height = y;
        content.end = waiting;
        content
    }

    /// Where a box is between the sides.
    fn across(&self, id: BoxId, around: &Style, margins: [i32; 4], free: i32) -> i32 {
        let style = self.style(id);
        let (is_left, is_right) = (style.margin[3].is_auto(), style.margin[1].is_auto());
        let is_middle = around.text.align == TextAlign::Everything;
        if (is_left && is_right) || (is_middle && !is_left && !is_right) {
            let free = free - margins[1] - margins[3];
            (free / 2).max(0) + margins[3]
        } else if is_left || (around.text.is_right_to_left && !is_right) {
            (free - margins[1]).max(0)
        } else {
            margins[3]
        }
    }

    /// Puts a floating box at its side, at `y` or below.
    pub(super) fn float(
        &mut self,
        id: BoxId,
        room: (i32, Option<i32>),
        y: i32,
        floats: &mut Floats,
        origin: (i32, i32),
        content: &mut Content,
    ) {
        let fragment = self.layout(id, Space::fit(room.0, room.1));
        let style = self.style(id);
        let [top, right, bottom, left] = self.margins(id, room.0);
        let size = (
            fragment.width + left + right,
            (fragment.height + top + bottom).max(0),
        );
        let y = if style.clear == Side::None {
            y + origin.1
        } else {
            (y + origin.1).max(floats.below(style.clear))
        };
        let sides = (origin.0, origin.0 + room.0);
        let (x, y) = floats.place(style.float == Side::Left, size, y, sides);
        let shift = self.shift(id, (fragment.width, fragment.height), room);
        content.put(x - origin.0 + left, y - origin.1 + top, shift, fragment);
    }

    /// The margin above a box, with those of the first boxes in it.
    fn top_margin(&self, id: BoxId, room: i32) -> Margin {
        let mut margin = Margin::new(self.style(id).margin[0].or_zero(room));
        let (border, padding) = self.edges(id, room);
        if self.is_separate(id) || border[0] + padding[0] > 0 {
            return margin;
        }
        if let Kind::Blocks(children) = &self.boxes[id].kind {
            for &child in children {
                let style = self.style(child);
                if style.is_loose() || style.float != Side::None {
                    continue;
                }
                if style.clear != Side::None {
                    break;
                }
                margin = margin.with(self.top_margin(child, room));
                if !self.is_nothing(child, room) {
                    break;
                }
                margin = margin.with(Margin::new(style.margin[2].or_zero(room)));
            }
        }
        margin
    }

    /// Does a box have no height, so that the margins on both sides of it touch?
    fn is_nothing(&self, id: BoxId, room: i32) -> bool {
        let style = self.style(id);
        let (border, padding) = self.edges(id, room);
        let has_height = |length: &crate::css::values::Length| length.get(None) > Some(0);
        if self.is_separate(id)
            || border[0] + border[2] + padding[0] + padding[2] > 0
            || has_height(&style.height)
            || has_height(&style.least.1)
        {
            return false;
        }
        match &self.boxes[id].kind {
            Kind::Blocks(children) => children.iter().all(|&child| {
                let style = self.style(child);
                style.is_loose() || style.float != Side::None || self.is_nothing(child, room)
            }),
            _ => false,
        }
    }
}
