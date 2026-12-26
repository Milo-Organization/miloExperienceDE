//! Where the letters of a text are, to mark them and to find the one below the mouse.

use super::surface::Surface;
use crate::flow::boxes::TextItem;
use alloc::vec::Vec;
use core::ops::Range;
use uno::drawing::Area;
use uno::text::{self, Style as Font};

/// How much of the color of a mark covers what is behind the text.
const SHARE: u32 = 128;

/// One line of a text on the page.
#[derive(Clone, Copy)]
pub struct Line<'a> {
    pub item: &'a TextItem,
    /// The part of the text that is in this line.
    pub range: &'a Range<usize>,
    pub is_right_to_left: bool,
    pub has_dots: bool,
}

impl Line<'_> {
    /// Tells for each letter where it starts and ends in the text, its left and right
    /// side, and whether it goes from right to left.
    fn letters(&self, tell: &mut dyn FnMut(Range<usize>, i32, i32, bool)) {
        let style = &self.item.style.text;
        let font = style.font();
        let shown = &self.item.text[self.range.clone()];
        let ends = shown
            .char_indices()
            .map(|(at, c)| self.range.start + at..self.range.start + at + c.len_utf8());
        let ends: Vec<Range<usize>> = ends.collect();
        // Text from right to left has its dots on the left, and never more room
        // between its letters.
        let (start, spacing) = match (self.is_right_to_left, self.has_dots) {
            (true, true) => (text::width(font, "…"), 0.0),
            (true, false) => (0, 0.0),
            (false, _) => (0, style.spacing),
        };
        text::places(font, shown, &mut |place, left, right, turns| {
            let more = |place: usize| start + (spacing * place as f32) as i32;
            if let Some(range) = ends.get(place) {
                tell(
                    range.clone(),
                    left + more(place),
                    right + more(place + 1),
                    turns,
                );
            }
        });
    }

    /// The place in the text that is closest to a point, counted from the left.
    pub fn place_at(&self, x: i32) -> usize {
        let (mut best, mut distance) = (self.range.start, u32::MAX);
        self.letters(&mut |range, left, right, turns| {
            let (start, end) = if turns { (right, left) } else { (left, right) };
            for (place, side) in [(range.start, start), (range.end, end)] {
                if side.abs_diff(x) < distance {
                    (best, distance) = (place, side.abs_diff(x));
                }
            }
        });
        best
    }
}

/// Joins the sides of letters that are next to each other.
#[derive(Default)]
struct Parts(Vec<(i32, i32)>);

impl Parts {
    fn add(&mut self, left: i32, right: i32) {
        match self.0.last_mut() {
            Some(last) if left <= last.1 && right >= last.0 => {
                *last = (last.0.min(left), last.1.max(right));
            }
            _ => self.0.push((left, right)),
        }
    }
}

/// The left and right sides of some letters of a text. In text of both directions, they
/// can be in several places.
pub fn parts(font: Font, text: &str, marked: Range<usize>) -> Vec<(i32, i32)> {
    let mut parts = Parts::default();
    if !marked.is_empty() {
        text::places(font, text, &mut |place, left, right, _| {
            if marked.contains(&place) {
                parts.add(left, right);
            }
        });
    }
    parts.0
}

impl Surface<'_> {
    /// Puts the color of marks behind a part of a line.
    pub(super) fn mark(&mut self, area: Area, line: Line, marked: &Range<usize>, color: u32) {
        let mut parts = Parts::default();
        line.letters(&mut |range, left, right, _| {
            if marked.contains(&range.start) {
                parts.add(left, right);
            }
        });
        self.mark_parts(area, &parts.0, color);
    }

    pub fn mark_parts(&mut self, area: Area, parts: &[(i32, i32)], color: u32) {
        for (left, right) in parts {
            let part = Area::new(area.x + left, area.y, right - left, area.height);
            self.canvas().shade(part, color, SHARE);
        }
    }
}
