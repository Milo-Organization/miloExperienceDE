//! Lines of text, with everything that is in them.

use super::boxes::{BoxId, Item, TextItem};
use super::floats::Floats;
use super::order::{self, Placed};
use super::{Content, Flow, Fragment, Loose, Piece, Space, What};
use crate::css::style::{Side, Style, TextAlign, TextStyle, VerticalAlign};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::ops::Range;
use uno::text::Ruler;

/// A part of text that has to stay together, with the spaces after it.
pub struct Chunk {
    /// Where the text without the spaces ends.
    pub word: usize,
    pub end: usize,
    /// The line has to end here.
    pub is_break: bool,
    /// The line can end here.
    pub can_break: bool,
}

/// Asian characters, which need no spaces between them.
fn stands_alone(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7A3}' | '\u{F900}'..='\u{FAFF}'
        | '\u{FF00}'..='\u{FF60}' | '\u{20000}'..='\u{3FFFF}')
}

/// Finds the next part of a text.
pub fn next_chunk(text: &str, start: usize, style: &TextStyle) -> Chunk {
    let mut before = None;
    let mut letters = text[start..].char_indices().peekable();
    while let Some((place, letter)) = letters.next() {
        let place = start + place;
        let after = place + letter.len_utf8();
        if letter == '\n' && style.white_space.keeps_lines {
            return Chunk {
                word: place,
                end: after,
                is_break: true,
                can_break: true,
            };
        }
        if letter == ' ' || letter == '\u{200B}' {
            let rest = text[place..].trim_start_matches([' ', '\u{200B}']);
            return Chunk {
                word: place,
                end: text.len() - rest.len(),
                is_break: false,
                can_break: true,
            };
        }
        let next = letters.peek().map(|(_, next)| *next);
        let can_break = match (letter, next) {
            (_, None) => false,
            ('-', Some(next)) => before.is_some_and(char::is_alphanumeric) && next.is_alphabetic(),
            ('—' | '–', Some(next)) => next.is_alphanumeric(),
            // Thai has no spaces between words either. Nobody can know where words end
            // without a dictionary, but these signs always start a syllable.
            ('\u{E00}'..='\u{E7F}', Some('\u{E40}'..='\u{E44}')) => {
                !matches!(letter, '\u{E40}'..='\u{E44}')
            }
            (letter, Some(next)) => {
                (stands_alone(letter) || stands_alone(next))
                    && !matches!(
                        next,
                        '。' | '、' | '，' | '」' | '）' | '！' | '？' | ' ' | ',' | '.' | ')'
                    )
                    && !matches!(letter, '「' | '（' | '(')
            }
        };
        if can_break {
            return Chunk {
                word: after,
                end: after,
                is_break: false,
                can_break: true,
            };
        }
        before = Some(letter);
    }
    Chunk {
        word: text.len(),
        end: text.len(),
        is_break: false,
        can_break: false,
    }
}

/// How wide a text is, with the room that a page wants between letters.
pub fn measure(style: &TextStyle, text: &str) -> i32 {
    let width = uno::text::width(style.font(), text);
    if style.spacing == 0.0 {
        return width;
    }
    width + (style.spacing * text.chars().count() as f32) as i32
}

pub(super) enum Kind {
    Text {
        item: Rc<TextItem>,
        range: Range<usize>,
        ruler: Ruler,
        /// How much of the width are spaces at the end.
        spaces: i32,
        letters: usize,
    },
    Open(BoxId),
    Close(BoxId),
    Thing(BoxId, Rc<Fragment>, [i32; 4]),
}

pub(super) struct Part {
    pub kind: Kind,
    pub width: i32,
}

impl Part {
    fn is_content(&self) -> bool {
        matches!(self.kind, Kind::Text { .. } | Kind::Thing(..))
    }
}

struct Writer<'f, 'a, 'b> {
    flow: &'f mut Flow<'a>,
    floats: &'b mut Floats,
    origin: (i32, i32),
    style: &'a Style,
    width: i32,
    y: i32,
    /// Between which places the line is.
    sides: (i32, i32),
    /// What is in the line for sure, and what comes after the last place where the
    /// line could end.
    line: Vec<Part>,
    pending: Vec<Part>,
    /// Elements that started in a line before.
    open: Vec<BoxId>,
    /// Floating boxes that did not fit next to the line.
    later: Vec<BoxId>,
    content: Content,
    count: i32,
    is_done: bool,
}

impl<'a> Flow<'a> {
    pub(super) fn lines(
        &mut self,
        id: BoxId,
        items: &[Item],
        width: i32,
        floats: &mut Floats,
        origin: (i32, i32),
    ) -> Content {
        let style = self.style(id);
        let mut writer = Writer {
            flow: self,
            floats,
            origin,
            style,
            width,
            y: 0,
            sides: (0, width),
            line: Vec::new(),
            pending: Vec::new(),
            open: Vec::new(),
            later: Vec::new(),
            content: Content::default(),
            count: 0,
            is_done: false,
        };
        writer.find_sides();
        for item in items {
            if writer.is_done {
                break;
            }
            writer.item(item);
        }
        writer.commit();
        writer.finish(true, false);
        let mut content = writer.content;
        content.height = writer.y;
        content.is_empty = writer.count == 0;
        content
    }
}

fn width_of(parts: &[Part]) -> i32 {
    parts.iter().map(|part| part.width).sum()
}

fn spaces_of(parts: &[Part]) -> i32 {
    let last = parts.iter().rev().find(|part| part.is_content());
    match last.map(|part| &part.kind) {
        Some(Kind::Text { spaces, .. }) => *spaces,
        _ => 0,
    }
}

impl Writer<'_, '_, '_> {
    /// How high the line is at least.
    fn least_height(&self) -> i32 {
        self.style.text.line()
    }

    fn find_sides(&mut self) {
        self.sides = (0, self.width);
        if !self.floats.is_empty() {
            let around = (self.origin.0, self.origin.0 + self.width);
            let y = self.origin.1 + self.y;
            let (left, right) = self.floats.room(y, self.least_height(), around);
            self.sides = (left - self.origin.0, right - self.origin.0);
        }
        if self.count == 0 {
            let indent = self.style.text.indent.or_zero(self.width);
            if self.turns() {
                self.sides.1 -= indent;
            } else {
                self.sides.0 += indent;
            }
        }
    }

    /// Do lines start on the right?
    fn turns(&self) -> bool {
        self.style.text.is_right_to_left
    }

    fn room(&self) -> i32 {
        self.sides.1 - self.sides.0
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Text(text) => self.text(text),
            Item::Open(id) => {
                let start = if self.turns() { 1 } else { 3 };
                let width = self.edge(*id, start);
                self.pending.push(Part {
                    kind: Kind::Open(*id),
                    width,
                });
            }
            Item::Close(id) => {
                let end = if self.turns() { 3 } else { 1 };
                let width = self.edge(*id, end);
                let part = Part {
                    kind: Kind::Close(*id),
                    width,
                };
                // This is never the start of a line.
                if self.pending.is_empty() {
                    self.line.push(part);
                } else {
                    self.pending.push(part);
                }
            }
            Item::Thing(id) => self.thing(*id),
            Item::Float(id) => {
                let fragment = self.flow.layout(*id, Space::fit(self.width, None));
                let margins = self.flow.margins(*id, self.width);
                let width = fragment.width + margins[1] + margins[3];
                let used = width_of(&self.line) + width_of(&self.pending);
                if used == 0 || used + width <= self.room() {
                    self.float(*id);
                } else {
                    self.later.push(*id);
                }
            }
            Item::Loose(id) => {
                let used = width_of(&self.line) + width_of(&self.pending);
                self.content.loose.push(Loose {
                    id: *id,
                    x: if self.turns() {
                        self.sides.1 - used
                    } else {
                        self.sides.0 + used
                    },
                    y: self.y,
                });
            }
            Item::Break(side) => {
                self.commit();
                self.finish(false, true);
                if *side != Side::None {
                    let below = self.floats.below(*side) - self.origin.1;
                    self.y = self.y.max(below);
                }
                self.find_sides();
            }
        }
    }

    /// How much room there is at a side of an element, up to its text.
    fn edge(&self, id: BoxId, side: usize) -> i32 {
        let (border, padding) = self.flow.edges(id, self.width);
        border[side] + padding[side] + self.flow.margins(id, self.width)[side]
    }

    fn float(&mut self, id: BoxId) {
        let room = (self.width, None);
        let (y, origin) = (self.y, self.origin);
        self.flow
            .float(id, room, y, self.floats, origin, &mut self.content);
        self.find_sides();
    }

    fn thing(&mut self, id: BoxId) {
        let can_break = self.style.text.white_space.wraps;
        if can_break {
            self.commit();
        }
        let fragment = self.flow.layout(id, Space::fit(self.width, None));
        let margins = self.flow.margins(id, self.width);
        let width = fragment.width + margins[1] + margins[3];
        self.pending.push(Part {
            kind: Kind::Thing(id, fragment, margins),
            width,
        });
        self.fit(can_break);
        if can_break {
            self.commit();
        }
    }

    fn text(&mut self, item: &Rc<TextItem>) {
        let style = &item.style.text;
        let (joins, wraps) = (style.white_space.joins, style.white_space.wraps);
        let mut start = 0;
        while start < item.text.len() && !self.is_done {
            let chunk = next_chunk(&item.text, start, style);
            let is_start = !self.line.iter().chain(&self.pending).any(Part::is_content);
            if chunk.end > start && !(joins && is_start && chunk.word == start) {
                let end = if chunk.is_break {
                    chunk.word
                } else {
                    chunk.end
                };
                self.pending.push(text_part(item, start..end, chunk.word));
                self.fit(wraps);
            }
            if (chunk.can_break && wraps) || chunk.is_break {
                self.commit();
            }
            if chunk.is_break {
                self.finish(false, true);
            }
            start = chunk.end;
        }
    }

    /// Ends the line before the pending part, if that does not fit any more.
    fn fit(&mut self, can_break: bool) {
        while can_break && !self.is_done {
            let used = width_of(&self.line);
            let wanted = width_of(&self.pending) - spaces_of(&self.pending);
            let room = self.room();
            if used + wanted <= room {
                return;
            }
            if self.line.iter().any(Part::is_content) {
                self.finish(false, false);
                continue;
            }
            // Further down could be more room next to what floats.
            let y = self.origin.1 + self.y;
            if room < self.width
                && let Some(next) = self.floats.next(y)
            {
                self.y = next - self.origin.1;
                self.find_sides();
                continue;
            }
            if !self.split(room - used) {
                return;
            }
        }
    }

    /// Splits a word that is longer than the line.
    fn split(&mut self, room: i32) -> bool {
        let Some(place) = self.pending.iter().position(Part::is_content) else {
            return false;
        };
        let before = width_of(&self.pending[..place]);
        let Kind::Text { item, range, .. } = &self.pending[place].kind else {
            return false;
        };
        let style = &item.style.text;
        if !style.breaks_words {
            return false;
        }
        let (item, range) = (item.clone(), range.clone());
        let mut width = 0;
        let mut end = range.start;
        let mut ruler = Ruler::new(style.font());
        for (count, (at, letter)) in item.text[range.clone()].char_indices().enumerate() {
            let after = range.start + at + letter.len_utf8();
            ruler.add(&item.text[range.start + at..after]);
            width = ruler.width() + (style.spacing * (count + 1) as f32) as i32;
            if before + width > room && count > 0 {
                break;
            }
            end = after;
        }
        if end >= range.end || width == 0 {
            return false;
        }
        let rest = self.pending.split_off(place + 1);
        self.pending.pop();
        self.pending.push(text_part(&item, range.start..end, end));
        self.commit();
        self.finish(false, false);
        let word = item.text[..range.end].trim_end_matches(' ').len().max(end);
        self.pending.push(text_part(&item, end..range.end, word));
        self.pending.extend(rest);
        true
    }

    /// Now the line can end after everything so far.
    fn commit(&mut self) {
        for part in self.pending.drain(..) {
            if let (
                Kind::Text {
                    item,
                    range,
                    spaces,
                    letters,
                    ..
                },
                Some(Part {
                    kind:
                        Kind::Text {
                            item: last,
                            range: known,
                            ruler,
                            spaces: last_spaces,
                            letters: last_letters,
                        },
                    width,
                }),
            ) = (&part.kind, self.line.last_mut())
                && Rc::ptr_eq(item, last)
                && known.end == range.start
            {
                ruler.add(&item.text[range.clone()]);
                known.end = range.end;
                *last_letters += letters;
                *last_spaces = if item.text[range.clone()].trim_matches(' ').is_empty() {
                    *last_spaces + spaces
                } else {
                    *spaces
                };
                let spacing = item.style.text.spacing * *last_letters as f32;
                *width = ruler.width() + spacing as i32;
                continue;
            }
            self.line.push(part);
        }
    }

    /// Ends the line. The pending part goes into the next one.
    fn finish(&mut self, is_last: bool, is_forced: bool) {
        let has_content = self.line.iter().any(Part::is_content);
        if !has_content && !is_forced {
            // Nothing gets a line, but elements that have started stay open.
            if is_last {
                self.line.clear();
            }
            return;
        }
        self.count += 1;
        let is_most = Some(self.count) == self.style.most_lines;
        let is_cut = is_most && !is_last;
        self.write(is_cut);
        self.is_done = is_cut;
        if is_cut {
            self.pending.clear();
        }
        for id in core::mem::take(&mut self.later) {
            self.float(id);
        }
        self.find_sides();
        // What is next has no spaces in front.
        while let Some(Part {
            kind: Kind::Text { item, range, .. },
            ..
        }) = self.pending.first()
            && item.style.text.white_space.joins
            && item.text[range.clone()].trim_matches(' ').is_empty()
        {
            self.pending.remove(0);
        }
    }

    /// Finds the places of everything in the line.
    fn write(&mut self, is_cut: bool) {
        let mut parts = core::mem::take(&mut self.line);
        trim_end(&mut parts);
        let room = self.room();
        let mut width = width_of(&parts);
        let mut has_dots = is_cut;
        if self.style.has_dots && width > room {
            has_dots = true;
        }
        if has_dots {
            cut(&mut parts, room);
            width = width_of(&parts);
        }
        let free = (room - width).max(0);
        let turns = self.turns();
        let start = self.sides.0
            + match self.style.text.align {
                TextAlign::Center | TextAlign::Everything => free / 2,
                TextAlign::Left => 0,
                TextAlign::Right => free,
                TextAlign::Start if turns => free,
                TextAlign::End if !turns => free,
                TextAlign::Start | TextAlign::End => 0,
            };
        let height = Height::of(self.flow, &self.open, &parts, self.style, self.width);
        let base = self.y + height.above;
        // What is behind elements comes first, the outer ones before the inner ones.
        let mut backs: Vec<(BoxId, usize, bool, usize)> = Vec::new();
        let mut shifts: Vec<i32> = Vec::new();
        let mut done = Vec::new();
        for &id in &self.open {
            let around = shifts.last().copied().unwrap_or(0);
            shifts.push(around + raised(self.flow.style(id), &self.style.text));
            backs.push((id, 0, false, done.len()));
            done.push(None);
        }
        let mut pieces = Vec::new();
        let parts = order::place(parts, start, turns);
        let ends: Vec<(i32, i32)> = parts
            .iter()
            .map(|placed| (placed.x, placed.x + placed.part.width))
            .collect();
        // Where the parts from one to another are, whatever their order is.
        let around = |from: usize, to: usize| {
            let ends = ends.get(from..to).unwrap_or(&[]);
            let left = ends.iter().map(|(left, _)| *left).min();
            let right = ends.iter().map(|(_, right)| *right).max();
            (left.unwrap_or(start), right.unwrap_or(start))
        };
        let last_text = parts.iter().rposition(|placed| placed.part.is_content());
        let count = parts.len();
        for (place, placed) in parts.into_iter().enumerate() {
            let shift = shifts.last().copied().unwrap_or(0);
            let Placed {
                part,
                x: before,
                is_right_to_left,
            } = placed;
            match part.kind {
                Kind::Text { item, range, .. } => {
                    let ascent = item.style.text.font().ascent();
                    pieces.push(Piece {
                        x: before,
                        y: base - shift - ascent,
                        what: What::Text {
                            item,
                            range,
                            width: part.width,
                            is_right_to_left,
                            has_dots: has_dots && last_text == Some(place),
                        },
                    });
                }
                Kind::Open(id) => {
                    backs.push((id, place, true, done.len()));
                    done.push(None);
                    shifts.push(shift + raised(self.flow.style(id), &self.style.text));
                    self.open.push(id);
                }
                Kind::Close(id) => {
                    shifts.pop();
                    self.open.pop();
                    if let Some((_, from, is_start, order)) = backs.pop() {
                        let sides = around(from, place + 1);
                        done[order] = self.back(id, sides, base - shift, (is_start, true));
                    }
                }
                Kind::Thing(id, fragment, margins) => {
                    let [top, _, bottom, left] = margins;
                    let y = match self.flow.style(id).vertical_align {
                        VerticalAlign::Top => self.y + top,
                        VerticalAlign::Bottom => {
                            self.y + height.above + height.below - fragment.height - bottom
                        }
                        _ => {
                            let above = height_above(self.flow, id, &fragment, margins, self.style);
                            base - shift - above + top
                        }
                    };
                    if let Some((_, last)) = fragment.baselines {
                        self.content.add_baselines(y, Some((last, last)));
                    }
                    let size = (fragment.width, fragment.height);
                    let shift = self.flow.shift(id, size, (self.width, None));
                    self.content.put(before + left, y, shift, fragment);
                    // Its place is the same as that of the text around.
                    pieces.extend(self.content.pieces.pop());
                }
            }
        }
        for (place, (id, from, is_start, order)) in backs.into_iter().enumerate() {
            let shift = shifts.get(place).copied().unwrap_or(0);
            let sides = around(from, count);
            done[order] = self.back(id, sides, base - shift, (is_start, false));
        }
        self.content.pieces.extend(done.into_iter().flatten());
        self.content.pieces.append(&mut pieces);
        self.content.add_baselines(base, Some((0, 0)));
        self.y += height.above + height.below;
    }

    /// What is behind an element in this line, if it shows anything there.
    fn back(&self, id: BoxId, sides: (i32, i32), base: i32, ends: (bool, bool)) -> Option<Piece> {
        let style = self.flow.style(id);
        let (border, padding) = self.flow.edges(id, self.width);
        let shows = !style.back_color.color(style.text.color).is_nothing()
            || !style.backs.is_empty()
            || !style.shadows.is_empty()
            || border.iter().any(|border| *border > 0);
        // Its margins are at the ends that are in this line.
        let margins = self.flow.margins(id, self.width);
        let (at_left, at_right) = if self.turns() { (ends.1, ends.0) } else { ends };
        let sides = (
            sides.0 + if at_left { margins[3] } else { 0 },
            sides.1 - if at_right { margins[1] } else { 0 },
        );
        if !shows || sides.1 <= sides.0 {
            return None;
        }
        let font = style.text.font();
        let top = base - font.ascent() - border[0] - padding[0];
        let around = border[0] + border[2] + padding[0] + padding[2];
        Some(Piece {
            x: sides.0,
            y: top,
            what: What::Back(
                id,
                sides.1 - sides.0,
                font.line_height() + around,
                (at_left, at_right),
            ),
        })
    }
}

pub(super) fn text_part(item: &Rc<TextItem>, range: Range<usize>, word: usize) -> Part {
    let style = &item.style.text;
    let mut ruler = Ruler::new(style.font());
    ruler.add(&item.text[range.start..word.min(range.end)]);
    let only_word = ruler.width();
    ruler.add(&item.text[word.min(range.end)..range.end]);
    let letters = item.text[range.clone()].chars().count();
    let mut spaces = ruler.width() - only_word;
    if !style.white_space.joins && !style.white_space.wraps {
        spaces = 0;
    }
    Part {
        width: ruler.width() + (style.spacing * letters as f32) as i32,
        kind: Kind::Text {
            item: item.clone(),
            range,
            ruler,
            spaces,
            letters,
        },
    }
}

/// Takes away spaces at the end of a line.
fn trim_end(parts: &mut Vec<Part>) {
    let Some(place) = parts.iter().rposition(Part::is_content) else {
        return;
    };
    let part = &mut parts[place];
    if let Kind::Text { item, range, .. } = &part.kind
        && item.style.text.white_space.joins
    {
        let text = item.text[range.clone()].trim_end_matches([' ', '\u{200B}']);
        if text.len() < range.len() {
            let end = range.start + text.len();
            if end == range.start {
                parts.remove(place);
                trim_end(parts);
            } else {
                *part = text_part(&item.clone(), range.start..end, end);
            }
        }
    }
}

/// Shortens a line, so that there is room for dots at the end.
fn cut(parts: &mut Vec<Part>, room: i32) {
    while let Some(place) = parts.iter().rposition(Part::is_content) {
        let before = width_of(&parts[..place]);
        let Kind::Text { item, range, .. } = &parts[place].kind else {
            if before + parts[place].width <= room || place == 0 {
                return;
            }
            parts.remove(place);
            continue;
        };
        let style = &item.style.text;
        let room = room - before - measure(style, "…");
        let mut end = range.start;
        let mut ruler = Ruler::new(style.font());
        for (count, (at, letter)) in item.text[range.clone()].char_indices().enumerate() {
            let after = range.start + at + letter.len_utf8();
            ruler.add(&item.text[range.start + at..after]);
            if ruler.width() + (style.spacing * (count + 1) as f32) as i32 > room {
                break;
            }
            end = after;
        }
        if end == range.start && place > 0 {
            parts.remove(place);
            continue;
        }
        let end = range.start + item.text[range.start..end].trim_end().len();
        parts[place] = text_part(&item.clone(), range.start..end, end);
        parts[place].width += measure(&item_style(&parts[place]), "…");
        return;
    }
}

fn item_style(part: &Part) -> TextStyle {
    match &part.kind {
        Kind::Text { item, .. } => item.style.text.clone(),
        _ => TextStyle::default(),
    }
}

/// How far an element is above the line that the text around it stands on.
fn raised(style: &Style, around: &TextStyle) -> i32 {
    match &style.vertical_align {
        VerticalAlign::Raised(length) => length.or_zero(style.text.line()),
        VerticalAlign::Middle => {
            let (own, around) = (style.text.font(), around.font());
            (around.ascent() - own.ascent()) / 3
        }
        _ => 0,
    }
}

/// How far a box in a line goes up from where the text stands.
fn height_above(
    flow: &Flow,
    id: BoxId,
    fragment: &Fragment,
    margins: [i32; 4],
    around: &Style,
) -> i32 {
    let whole = fragment.height + margins[0] + margins[2];
    match &flow.style(id).vertical_align {
        VerticalAlign::Middle => whole / 2 + around.text.font().size / 4,
        align => {
            let own = match fragment.baselines {
                Some((_, last)) if !flow.style(id).is_clipped() => last + margins[0],
                _ => whole,
            };
            own + match align {
                VerticalAlign::Raised(length) => length.or_zero(flow.style(id).text.line()),
                _ => 0,
            }
        }
    }
}

/// How high a line is, above and below where the text stands.
struct Height {
    above: i32,
    below: i32,
}

impl Height {
    fn of(flow: &Flow, open: &[BoxId], parts: &[Part], around: &Style, _room: i32) -> Self {
        let mut height = Self {
            above: i32::MIN / 2,
            below: i32::MIN / 2,
        };
        height.text(&around.text, 0);
        let mut shifts: Vec<i32> = Vec::new();
        let last = |shifts: &[i32]| shifts.last().copied().unwrap_or(0);
        for &id in open {
            shifts.push(last(&shifts) + raised(flow.style(id), &around.text));
        }
        let mut least = 0;
        for part in parts {
            let shift = last(&shifts);
            match &part.kind {
                Kind::Text { item, .. } => height.text(&item.style.text, shift),
                Kind::Open(id) => {
                    shifts.push(shift + raised(flow.style(*id), &around.text));
                }
                Kind::Close(_) => {
                    shifts.pop();
                }
                Kind::Thing(id, fragment, margins) => {
                    let whole = fragment.height + margins[0] + margins[2];
                    let align = &flow.style(*id).vertical_align;
                    if matches!(align, VerticalAlign::Top | VerticalAlign::Bottom) {
                        least = least.max(whole);
                        continue;
                    }
                    let above = height_above(flow, *id, fragment, *margins, around);
                    height.add(above + shift, whole - above - shift);
                }
            }
        }
        height.below = height.below.max(least - height.above);
        height
    }

    fn add(&mut self, above: i32, below: i32) {
        self.above = self.above.max(above);
        self.below = self.below.max(below);
    }

    fn text(&mut self, style: &TextStyle, shift: i32) {
        let font = style.font();
        let line = style.line();
        let spare = line - font.line_height();
        let above = font.ascent() + spare.div_euclid(2);
        self.add(above + shift, line - above - shift);
    }
}
