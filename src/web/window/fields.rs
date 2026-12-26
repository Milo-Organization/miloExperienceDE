//! Fields of forms: how they look on the page, and typing in them.

use super::marks::Step;
use super::view::View;
use crate::css::select::Part;
use crate::css::style::Style;
use crate::flow::boxes::TextItem;
use crate::pages::form::{Input, Kind};
use crate::pages::tree::Id;
use crate::pages::typed::Typed;
use crate::paint::marks;
use crate::paint::surface::{Others, Surface, dots};
use crate::paint::{Clip, Item, Shape, corners};
use crate::pictures::Picture;
use crate::pictures::drawing::Drawing;
use crate::pictures::store::Store;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use uno::drawing::{Area, Corners};
use uno::icons::Icon;
use uno::text::{self, Ruler, Style as Font};

/// How many drawings to keep.
const MOST_DRAWINGS: usize = 400;

impl Typed {
    /// The characters as they are shown.
    fn shown(&self, range: Range<usize>) -> String {
        if self.is_secret {
            dots(range.len())
        } else {
            self.text[range].iter().collect()
        }
    }

    /// The parts that go below each other. Only fields with lines have several.
    fn rows(&self, font: Font, width: i32) -> Vec<Range<usize>> {
        if !self.has_lines {
            return alloc::vec![Range {
                start: 0,
                end: self.text.len()
            }];
        }
        let mut rows = Vec::new();
        let (mut start, mut space) = (0, None);
        let mut ruler = Ruler::new(font);
        let mut place = 0;
        while place < self.text.len() {
            let c = self.text[place];
            if c == '\n' {
                rows.push(start..place);
                (start, space, ruler) = (place + 1, None, Ruler::new(font));
                place += 1;
                continue;
            }
            ruler.add(c.encode_utf8(&mut [0; 4]));
            if ruler.width() > width && place > start && c != ' ' {
                let end = space.map_or(place, |space: usize| space + 1);
                rows.push(start..end);
                (start, space, ruler) = (end, None, Ruler::new(font));
                place = end;
                continue;
            }
            if c == ' ' {
                space = Some(place);
            }
            place += 1;
        }
        rows.push(start..self.text.len());
        rows
    }

    /// The row with the cursor, and how far to the right it is there.
    fn cursor_place(&self, rows: &[Range<usize>], font: Font) -> (usize, i32) {
        let next = rows.iter().position(|row| row.start > self.cursor);
        let row = next.unwrap_or(rows.len()) - 1;
        let place = self.cursor.min(rows[row].end) - rows[row].start;
        let shown = self.shown(rows[row].clone());
        (row, text::cursor(font, &shown, place))
    }

    /// The place where someone clicked, counted from the corner of the text.
    fn place_at(&self, (x, y): (i32, i32), width: i32, font: Font, turns: bool) -> usize {
        let rows = self.rows(font, width);
        let (left, top) = self.moved.get();
        let row = ((y + top) / font.line_height()).clamp(0, rows.len() as i32 - 1);
        let row = rows[row as usize].clone();
        let start = row.start;
        let shown = self.shown(row);
        let x = x + left - inset(font, &shown, width, turns);
        start + text::place_at(font, &shown, x)
    }

    /// Moves the text, but only as far as needed to see the cursor.
    fn move_to(&self, (row, along): (usize, i32), size: (i32, i32), font: Font) -> (i32, i32) {
        let line = font.line_height();
        let (left, top) = self.moved.get();
        let left = left.max(along + 2 - size.0).min(along);
        let top = if self.has_lines {
            let row = row as i32 * line;
            top.max(row + line - size.1.max(line)).min(row)
        } else {
            0
        };
        self.moved.set((left, top));
        (left, top)
    }
}

/// How far a text is from the left, if it starts on the right.
fn inset(font: Font, text: &str, width: i32, is_right_to_left: bool) -> i32 {
    if !is_right_to_left {
        return 0;
    }
    // The cursor needs some room, too.
    (width - 2 - text::width(font, text)).max(0)
}

impl View {
    /// The box around a field, and the part inside of its border.
    pub fn field_area(&self, node: Id) -> Option<(Area, Area)> {
        let outer = self.list.area_of(node)?;
        let mut items = self.list.items.iter();
        let inner = items.find(|item| matches!(item.shape, Shape::Field(id) if id == node));
        let shift = outer.hold.shift(self.scroll);
        let inner = inner.map_or(outer.area, |item| item.area);
        Some((outer.area.moved(0, shift), inner.moved(0, shift)))
    }

    /// The text field that gets what is typed.
    pub fn typing(&mut self) -> Option<&mut Typed> {
        let field = self.document.as_ref()?.field(self.focus?)?;
        match self.inputs.get_mut(field) {
            Input::Text(typed) => Some(typed),
            _ => None,
        }
    }

    /// Puts the cursor into a field where the mouse is on the page. If it `goes_on`,
    /// everything up to there gets marked.
    pub fn click_text(&mut self, node: Id, (x, y): (i32, i32), step: Step, goes_on: bool) {
        let Some((outer, area)) = self.field_area(node) else {
            return;
        };
        let Some(style) = self.styles.get(node) else {
            return;
        };
        let (font, turns) = (style.text.font(), style.text.is_right_to_left);
        if let Some(typed) = self.typing() {
            // The mouse can be on the label of the field.
            if typed.has_lines && !goes_on && !outer.contains(x, y) {
                return;
            }
            let y = if typed.has_lines { y - area.y } else { 0 };
            let place = typed.place_at((x - area.x, y), area.width, font, turns);
            let start = if goes_on { typed.start } else { place };
            typed.mark(start, place);
            match step {
                Step::Letter => {}
                Step::Word => typed.mark_word(),
                Step::Block => typed.mark_line(),
            }
        }
    }

    /// Goes to the next text field, or the one before.
    pub fn focus_next(&mut self, is_back: bool, height: i32) {
        let Some(document) = &self.document else {
            return;
        };
        let fields = &document.fields;
        let is_text = |&place: &usize| {
            let field = &fields[place];
            matches!(field.kind, Kind::Text | Kind::Secret | Kind::Area)
                && !field.is_off
                && self.field_area(field.node).is_some()
        };
        let is_it = |focus: Id| fields.iter().position(|field| field.node == focus);
        let next = match (self.focus.and_then(is_it), is_back) {
            (now, false) => (now.map_or(0, |now| now + 1)..fields.len()).find(is_text),
            (now, true) => (0..now.unwrap_or(fields.len())).rev().find(is_text),
        };
        let next = next.map(|place| fields[place].node);
        self.focus = next;
        if let Some(typed) = self.typing() {
            typed.mark_all();
        }
        if let Some((area, _)) = next.and_then(|next| self.field_area(next)) {
            let is_seen = area.y >= self.scroll && area.bottom() <= self.scroll + height;
            if !is_seen {
                self.goal = (area.y - height / 3).clamp(0, self.last(height));
            }
        }
    }
}

/// The area with the border, if this is the one inside.
fn outside(style: &Style, area: Area) -> Area {
    let edge = |side: usize| style.border[side].size() + style.padding[side].or_zero(area.width);
    Area::new(
        area.x - edge(3),
        area.y - edge(0),
        area.width + edge(1) + edge(3),
        area.height + edge(0) + edge(2),
    )
}

impl Others for View {
    fn pictures(&mut self) -> &mut Store {
        &mut self.pictures
    }

    fn address(&self, address: &Arc<str>) -> Arc<str> {
        match &self.document {
            Some(document) => document.whole(address),
            None => address.clone(),
        }
    }

    fn drawing(&mut self, id: Id, style: &Style, size: (i32, i32)) -> Option<Picture> {
        let key = (id, size.0, size.1);
        if self.drawings.len() >= MOST_DRAWINGS {
            self.drawings.clear();
        }
        let document = self.document.as_ref()?;
        let styles = &self.styles;
        let drawing = self.drawings.entry(key).or_insert_with(|| {
            Drawing::new(&document.tree, id, styles)?.draw(size.0, size.1, style.turn)
        });
        drawing.clone()
    }

    fn marked(&self, text: &TextItem) -> Option<(Range<usize>, u32)> {
        Some((self.marked_in(text)?, self.accent.0))
    }

    fn sound(&mut self, surface: &mut Surface, node: Id, style: &Style, area: Area) {
        self.draw_controls(surface, node, style, area);
    }

    fn poster(&self, node: Id) -> Option<Arc<str>> {
        self.document.as_ref()?.images.get(&node).cloned()
    }

    fn film_size(&self, node: Id) -> Option<(i32, i32)> {
        self.sounds.players.get(&node)?.film_size()
    }

    fn film(&mut self, node: Id, size: (i32, i32)) -> Option<Arc<Picture>> {
        self.sounds.players.get(&node)?.picture(size)
    }

    fn film_controls(&mut self, surface: &mut Surface, node: Id, area: Area) {
        self.draw_film_controls(surface, node, area);
    }

    fn field(&mut self, surface: &mut Surface, item: &Item, area: Area) {
        let Some(document) = &self.document else {
            return;
        };
        let Shape::Field(node) = item.shape else {
            return;
        };
        let Some(field) = document.field(node) else {
            return;
        };
        let style = &*item.style;
        let color = style.text.color;
        let (font, alpha) = (style.text.font(), (color.alpha() * item.alpha) >> 8);
        let outer = outside(style, area);
        let has_focus = self.focus == Some(node);
        if has_focus && style.has_own_look {
            let round = corners(style, outer);
            let ring = self.accent.0;
            surface.canvas().round_line(outer, round, 2, ring, 256);
        }
        match (&field.kind, &*self.inputs.get(field)) {
            (_, Input::Text(typed)) => {
                let clip = Clip {
                    area,
                    corners: Corners::default(),
                };
                let part = self.styles.part(field.node, Part::Placeholder);
                let hint = part.map_or(color, |part| part.text.color);
                surface.within(clip, |surface| {
                    let line = font.line_height();
                    let y = if typed.has_lines {
                        area.y
                    } else {
                        area.y + (area.height - line) / 2
                    };
                    let turns = style.text.is_right_to_left;
                    if typed.text.is_empty() {
                        let alpha = (hint.alpha() * item.alpha) >> 8;
                        let text = &field.hint;
                        let x = area.x + inset(font, text, area.width, turns);
                        let mut canvas = surface.canvas();
                        canvas.write_faded(x, y, font, text, hint.plain(), alpha);
                    }
                    let rows = typed.rows(font, area.width);
                    let cursor = typed.cursor_place(&rows, font);
                    let (left, top) = if has_focus {
                        typed.move_to(cursor, (area.width, area.height), font)
                    } else {
                        typed.moved.take()
                    };
                    let marked = typed.marked();
                    for (number, row) in rows.iter().enumerate() {
                        let y = y + number as i32 * line - top;
                        if y + line >= area.y && y < area.bottom() {
                            let text = typed.shown(row.clone());
                            let x = area.x - left + inset(font, &text, area.width, turns);
                            if has_focus {
                                let start = marked.start.max(row.start) - row.start;
                                let end = marked.end.clamp(row.start, row.end) - row.start;
                                let parts = marks::parts(font, &text, start..end);
                                let line = Area::new(x, y, 0, line);
                                surface.mark_parts(line, &parts, self.accent.0);
                            }
                            let mut canvas = surface.canvas();
                            canvas.write_faded(x, y, font, &text, color.plain(), alpha);
                        }
                    }
                    if has_focus {
                        let y = y + cursor.0 as i32 * line - top;
                        let shown = typed.shown(rows[cursor.0].clone());
                        let start = area.x - left + inset(font, &shown, area.width, turns);
                        let place = Area::new(start + cursor.1, y, 2, line);
                        surface.canvas().fill(place, color.plain());
                    }
                });
            }
            (Kind::Choice(options), &Input::Chosen(chosen)) => {
                let text = options.get(chosen).map_or("", |(text, _)| text);
                let y = area.y + (area.height - font.line_height()) / 2;
                let room = Area::new(area.x, y, area.width, font.line_height());
                let mut canvas = surface.canvas();
                canvas.write_left(room, font, text, color.plain());
                if style.has_own_look {
                    let arrow = Area::new(outer.right() - 21, outer.y, 16, outer.height);
                    canvas.icon(arrow, 14, Icon::ARROW_DOWN, color.plain());
                }
            }
            (kind, &Input::On(true)) if style.has_own_look => {
                let (back, front) = self.accent;
                let mut canvas = surface.canvas();
                if *kind == Kind::Radio {
                    let size = outer.width.min(outer.height);
                    canvas.round(outer, size, back, 256);
                    canvas.round(outer.inside(size / 3), size, front, 256);
                } else {
                    canvas.round(outer, 3, back, 256);
                    canvas.icon(outer, outer.height - 2, Icon::CHECK, front);
                }
            }
            _ => {}
        }
    }
}
