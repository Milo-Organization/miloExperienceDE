//! How narrow and how wide boxes can be, before they have a place.

use super::Flow;
use super::boxes::{BoxId, Item, Kind};
use super::lines::{measure, next_chunk};
use crate::css::style::{Display, Side, Style};
use crate::css::values::Length;

impl Flow<'_> {
    /// The smallest and the largest useful width of a box, with its margins.
    pub(super) fn range(&mut self, id: BoxId) -> (i32, i32) {
        if let Some(range) = self.ranges[id] {
            return range;
        }
        let range = self.find_range(id);
        self.ranges[id] = Some(range);
        range
    }

    fn find_range(&mut self, id: BoxId) -> (i32, i32) {
        let style = self.style(id);
        let margins = self.margins(id, 0);
        let beside = margins[1] + margins[3];
        if let Kind::Thing(thing) = &self.boxes[id].kind {
            let width = self.natural_size(id, thing).0;
            let depends = style.width.has_percent() || style.most.0.has_percent();
            return (if depends { 0 } else { width } + beside, width + beside);
        }
        let (border, padding) = self.edges(id, 0);
        let around = border[1] + border[3] + padding[1] + padding[3];
        let more = if style.is_border_box { 0 } else { around };
        let exact = |length: &Length| (!length.has_percent()).then(|| length.get(None)).flatten();
        let (mut least, mut most) = if let Some(width) = exact(&style.width) {
            let width = (width + more).max(around);
            (width, width)
        } else {
            let (least, most) = self.content_range(id);
            let (least, most) = (least + around, most.max(least) + around);
            match style.width {
                Length::Least => (least, least),
                Length::Most => (most, most),
                _ => (least, most),
            }
        };
        if let Some(limit) = exact(&style.most.0) {
            (least, most) = (least.min(limit + more), most.min(limit + more));
        }
        if let Some(limit) = exact(&style.least.0) {
            (least, most) = (least.max(limit + more), most.max(limit + more));
        }
        (least + beside, most + beside)
    }

    /// The same for what is in a box.
    pub(super) fn content_range(&mut self, id: BoxId) -> (i32, i32) {
        let block = &self.boxes[id];
        let style = &*block.style;
        match &block.kind {
            Kind::Blocks(children) => {
                let mut range = (0, 0);
                let mut floating = 0;
                for &child in children {
                    let own = self.style(child);
                    if own.is_loose() {
                        continue;
                    }
                    let (least, most) = self.range(child);
                    range.0 = range.0.max(least);
                    if own.float == Side::None {
                        range.1 = range.1.max(most);
                        if own.clear != Side::None {
                            floating = 0;
                        }
                    } else {
                        floating += most;
                        range.1 = range.1.max(floating);
                    }
                }
                range
            }
            Kind::Lines(items) => self.lines_range(items, style),
            Kind::Flex(children) => {
                let gap = style.gap.0.get(None).unwrap_or(0);
                let mut range = (0, 0);
                let mut count = 0;
                for &child in children {
                    if self.style(child).is_loose() {
                        continue;
                    }
                    let (least, most) = self.range(child);
                    count += 1;
                    if style.flex_column {
                        range = (range.0.max(least), range.1.max(most));
                    } else if style.flex_wrap {
                        range = (range.0.max(least), range.1 + most);
                    } else {
                        range = (range.0 + least, range.1 + most);
                    }
                }
                if !style.flex_column && count > 1 {
                    let gaps = gap * (count - 1);
                    range.1 += gaps;
                    if !style.flex_wrap {
                        range.0 += gaps;
                    }
                }
                range
            }
            Kind::Grid(children) => self.grid_range(style, children),
            Kind::Table(children) => match style.display {
                Display::Table | Display::InlineTable => self.table_range(id, children),
                // Rows without a table.
                _ => {
                    let mut range = (0, 0);
                    for &child in children {
                        let own = self.range(child);
                        range = (range.0 + own.0, range.1 + own.1);
                    }
                    range
                }
            },
            Kind::Thing(thing) => {
                let width = self.natural_size(id, thing).0;
                (width, width)
            }
        }
    }

    fn lines_range(&mut self, items: &[Item], around: &Style) -> (i32, i32) {
        let mut least = 0;
        let mut most = 0;
        let mut word = 0;
        let mut line = around.text.indent.get(None).unwrap_or(0);
        // Spaces at the end of a line do not count.
        let mut spaces = 0;
        for item in items {
            match item {
                Item::Text(item) => {
                    let style = &item.style.text;
                    let wraps = style.white_space.wraps;
                    let mut start = 0;
                    while start < item.text.len() {
                        let chunk = next_chunk(&item.text, start, style);
                        let end = if chunk.is_break {
                            chunk.word
                        } else {
                            chunk.end
                        };
                        let only = measure(style, &item.text[start..chunk.word]);
                        let whole = if end == chunk.word {
                            only
                        } else {
                            measure(style, &item.text[start..end])
                        };
                        if only > 0 {
                            line += spaces;
                            spaces = 0;
                        }
                        word += only;
                        line += only;
                        spaces += whole - only;
                        most = most.max(line);
                        least = least.max(word);
                        if chunk.can_break && wraps {
                            word = 0;
                        } else {
                            word += whole - only;
                        }
                        if chunk.is_break {
                            (line, word, spaces) = (0, 0, 0);
                        }
                        start = chunk.end;
                    }
                }
                Item::Open(id) | Item::Close(id) => {
                    let side = if matches!(item, Item::Open(_)) { 3 } else { 1 };
                    let (border, padding) = self.edges(*id, 0);
                    let width = border[side] + padding[side] + self.margins(*id, 0)[side];
                    line += width;
                    word += width;
                    most = most.max(line);
                    least = least.max(word);
                }
                Item::Thing(id) => {
                    let (narrow, wide) = self.range(*id);
                    line += spaces + wide;
                    spaces = 0;
                    if around.text.white_space.wraps {
                        word = narrow;
                    } else {
                        word += narrow;
                    }
                    most = most.max(line);
                    least = least.max(word);
                    if around.text.white_space.wraps {
                        word = 0;
                    }
                }
                Item::Float(id) => {
                    let (narrow, wide) = self.range(*id);
                    line += wide;
                    most = most.max(line);
                    least = least.max(narrow);
                }
                Item::Loose(_) => {}
                Item::Break(_) => (line, word, spaces) = (0, 0, 0),
            }
        }
        (least, most.max(least))
    }
}
