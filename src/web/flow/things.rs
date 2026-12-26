//! Sizes of pictures, fields and other things that are not made of boxes.

use super::boxes::{BoxId, Thing};
use super::{Flow, Fragment, Margin, Space};
use crate::css::style::Style;
use crate::css::values::Length;
use crate::pages::tree::Id;

impl Flow<'_> {
    pub(super) fn thing(&mut self, id: BoxId, thing: &Thing, space: Space) -> Fragment {
        let (border, padding) = self.edges(id, space.width);
        let around = (
            border[1] + border[3] + padding[1] + padding[3],
            border[0] + border[2] + padding[0] + padding[2],
        );
        let style = self.style(id);
        let (width, height) = self.size_of(id, thing, space);
        let baselines = matches!(thing, Thing::Field(_)).then(|| {
            let font = style.text.font();
            let is_area = self.is_area(thing);
            let free = if is_area {
                0
            } else {
                (height - around.1 - font.line_height()).max(0) / 2
            };
            let base = border[0] + padding[0] + free + font.ascent();
            (base, base)
        });
        Fragment {
            of: id,
            width,
            height,
            border,
            padding,
            baselines,
            end: Margin::new(style.margin[2].or_zero(space.width)),
            ..Fragment::default()
        }
    }

    fn is_area(&self, thing: &Thing) -> bool {
        matches!(thing, Thing::Field(node) if self.tree.is(*node, "textarea"))
    }

    /// The size with the border in some space.
    fn size_of(&self, id: BoxId, thing: &Thing, space: Space) -> (i32, i32) {
        let style = self.style(id);
        let (border, padding) = self.edges(id, space.width);
        let around = (
            border[1] + border[3] + padding[1] + padding[3],
            border[0] + border[2] + padding[0] + padding[2],
        );
        let more = if style.is_border_box { (0, 0) } else { around };
        let (natural, ratio) = self.natural(thing, style);
        let ratio = style.aspect.or(ratio).filter(|ratio| *ratio > 0.0);
        // Sizes in here are without the border.
        let inside = |length: &Length, room: Option<i32>, more: i32, around: i32| {
            length.get(room).map(|size| (size + more - around).max(0))
        };
        let across = |length: &Length| inside(length, Some(space.width), more.0, around.0);
        let down = |length: &Length| inside(length, space.height, more.1, around.1);
        let width = match space.force.0 {
            Some(width) => Some((width - around.0).max(0)),
            None => across(&style.width),
        };
        let height = match space.force.1 {
            Some(height) => Some((height - around.1).max(0)),
            None => down(&style.height),
        };
        let by_width = |width: i32, usual: i32| {
            ratio.map_or(usual, |ratio| (width as f32 / ratio + 0.5) as i32)
        };
        let by_height = |height: i32, usual: i32| {
            ratio.map_or(usual, |ratio| (height as f32 * ratio + 0.5) as i32)
        };
        let mut size = match (width, height) {
            (Some(width), Some(height)) => (width, height),
            (Some(width), None) => (width, by_width(width, natural.1)),
            (None, Some(height)) => (by_height(height, natural.0), height),
            (None, None) => natural,
        };
        // Limits keep the shape, unless both sizes are given.
        if space.force.0.is_none() {
            let least = across(&style.least.0).unwrap_or(0);
            let limited = size
                .0
                .min(across(&style.most.0).unwrap_or(i32::MAX))
                .max(least);
            if limited != size.0 {
                size.0 = limited;
                if height.is_none() {
                    size.1 = by_width(limited, size.1);
                }
            }
        }
        if space.force.1.is_none() {
            let least = down(&style.least.1).unwrap_or(0);
            let limited = size
                .1
                .min(down(&style.most.1).unwrap_or(i32::MAX))
                .max(least);
            if limited != size.1 {
                size.1 = limited;
                if width.is_none() {
                    size.0 = by_height(limited, size.0);
                }
            }
        }
        (size.0 + around.0, size.1 + around.1)
    }

    /// The size with the border where nothing else counts.
    pub(super) fn natural_size(&self, id: BoxId, thing: &Thing) -> (i32, i32) {
        self.size_of(id, thing, Space::fit(0, None))
    }

    /// The size of the thing itself, and its width divided by its height.
    fn natural(&self, thing: &Thing, style: &Style) -> ((i32, i32), Option<f32>) {
        match thing {
            Thing::Picture(address) => match self.pictures.size(address) {
                Some((width, height)) if height > 0 => {
                    ((width, height), Some(width as f32 / height as f32))
                }
                _ => ((0, 0), None),
            },
            Thing::Field(node) => (self.field_size(*node, style), None),
            Thing::Drawing(node) => self.drawing_size(*node),
            Thing::Sound(_) => (crate::window::controls::SIZE, None),
            Thing::Film(node) => {
                let poster = || self.pictures.size(&self.pictures.of(*node)?);
                match self.pictures.film(*node).or_else(poster) {
                    Some(size) if size.1 > 0 => (size, Some(size.0 as f32 / size.1 as f32)),
                    _ => ((300, 150), None),
                }
            }
            Thing::Empty => ((300, 150), None),
        }
    }

    fn number(&self, node: Id, name: &str) -> Option<i32> {
        let value = self.tree.element(node)?.get(name)?;
        let digits = value.trim_ascii();
        let end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        if digits[end..].starts_with('%') {
            return None;
        }
        digits[..end].parse().ok()
    }

    fn drawing_size(&self, node: Id) -> ((i32, i32), Option<f32>) {
        let element = self.tree.element(node);
        let area = element.and_then(|element| {
            let mut numbers = element
                .get("viewBox")
                .or_else(|| element.get("viewbox"))?
                .split([' ', ',', '\n', '\t'])
                .filter(|part| !part.is_empty())
                .filter_map(|part| part.parse::<f32>().ok());
            let (_, _) = (numbers.next()?, numbers.next()?);
            Some((numbers.next()?, numbers.next()?))
        });
        let area = area.filter(|(width, height)| *width > 0.0 && *height > 0.0);
        let ratio = area.map(|(width, height)| width / height);
        let (width, height) = (self.number(node, "width"), self.number(node, "height"));
        let size = match (width, height, ratio) {
            (Some(width), Some(height), _) => (width, height),
            (Some(width), None, Some(ratio)) => (width, (width as f32 / ratio) as i32),
            (None, Some(height), Some(ratio)) => ((height as f32 * ratio) as i32, height),
            (width, height, None) => (width.unwrap_or(300), height.unwrap_or(150)),
            (None, None, Some(ratio)) => (300, (300.0 / ratio) as i32),
        };
        let given = (size.0 > 0 && size.1 > 0).then(|| size.0 as f32 / size.1 as f32);
        (size, ratio.or(given))
    }

    /// How large a field of a form is, if the page does not say.
    fn field_size(&self, node: Id, style: &Style) -> (i32, i32) {
        let font = style.text.font();
        let line = style.text.line().max(font.line_height());
        let letter = uno::text::width(font, "0").max(1);
        let Some(element) = self.tree.element(node) else {
            return (0, 0);
        };
        if element.is("textarea") {
            let columns = self.number(node, "cols").unwrap_or(20).clamp(1, 1000);
            let rows = self.number(node, "rows").unwrap_or(2).clamp(1, 1000);
            return (columns * letter + 4, rows * line);
        }
        if element.is("select") {
            let mut widest = 0;
            let mut waiting = alloc::vec![node];
            while let Some(id) = waiting.pop() {
                if self.tree.is(id, "option") {
                    let text = self.tree.text(id);
                    let text = text.split_ascii_whitespace();
                    let space = uno::text::width(font, " ");
                    let width = text.map(|word| uno::text::width(font, word) + space).sum();
                    widest = widest.max(width);
                } else {
                    waiting.extend(self.tree.children(id));
                }
            }
            // With room for the arrow.
            return (widest.min(400) + font.size + 6, line);
        }
        let kind = element.get("type").unwrap_or("").to_ascii_lowercase();
        match kind.as_str() {
            "checkbox" | "radio" => (13, 13),
            "range" => (129, 16),
            "color" => (44, 23),
            "file" => (letter * 24, line),
            "date" | "time" | "month" | "week" | "datetime-local" => (letter * 14, line),
            _ => {
                let size = self.number(node, "size").filter(|size| *size > 0);
                (size.unwrap_or(20).min(1000) * letter, line)
            }
        }
    }
}
