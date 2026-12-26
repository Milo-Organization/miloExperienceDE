//! The part of a page that someone marked to copy it.

use super::view::View;
use crate::css::cascade::Styles;
use crate::css::style::Display;
use crate::flow::boxes::TextItem;
use crate::pages::tree::{Content, Id, Tree};
use crate::paint::marks::Line;
use crate::paint::{Item, List, Shape};
use alloc::collections::BTreeMap;
use alloc::string::String;
use core::ops::Range;

/// A place in the text of a page.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Spot {
    /// Which text of the page it is.
    pub text: usize,
    /// How many bytes of it are before this.
    pub at: usize,
}

/// How much someone marks at once.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Letter,
    Word,
    /// Everything up to the next line that starts by itself.
    Block,
}

/// Do two letters belong to the same word?
pub fn is_in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

/// The word around a place, or the one letter after it if there is none.
pub fn word_around(text: &str, at: usize) -> Range<usize> {
    let (before, after) = text.split_at(at);
    let ending = before.trim_end_matches(is_in_word).len();
    let rest = after.trim_start_matches(is_in_word).len();
    let end = text.len() - rest;
    if ending < end {
        return ending..end;
    }
    at..at + after.chars().next().map_or(0, char::len_utf8)
}

/// Deeper than this, nobody looks for text.
const DEEPEST: usize = 300;

/// Can someone mark this?
fn is_open(text: &TextItem) -> bool {
    text.source.is_some() && text.style.text.can_mark
}

impl List {
    /// Every line of text that can be marked, in the order in which they are drawn.
    fn lines(&self) -> impl Iterator<Item = (&Item, Line<'_>)> {
        self.items.iter().filter_map(|item| match &item.shape {
            Shape::Text {
                item: text,
                range,
                is_right_to_left,
                has_dots,
            } if is_open(text) => {
                let line = Line {
                    item: text,
                    range,
                    is_right_to_left: *is_right_to_left,
                    has_dots: *has_dots,
                };
                Some((item, line))
            }
            _ => None,
        })
    }

    /// Every text that can be marked. Those in several lines come several times.
    fn texts(&self) -> impl Iterator<Item = &TextItem> {
        self.lines().map(|(_, line)| line.item)
    }

    fn text(&self, place: usize) -> Option<&TextItem> {
        self.texts().find(|text| text.place == place)
    }

    /// The text that shows a part of the page.
    pub fn text_of(&self, source: Id) -> Option<&TextItem> {
        self.texts().find(|text| text.source == Some(source))
    }
}

impl View {
    /// Everything that is marked, from the first letter to the last one.
    fn span(&self) -> Option<Range<Spot>> {
        let (one, two) = self.marks?;
        (one != two).then(|| one.min(two)..one.max(two))
    }

    pub fn has_marks(&self) -> bool {
        self.span().is_some()
    }

    /// The part of a text that is marked.
    pub fn marked_in(&self, text: &TextItem) -> Option<Range<usize>> {
        let span = self.span().filter(|_| is_open(text))?;
        if !(span.start.text..=span.end.text).contains(&text.place) {
            return None;
        }
        let near = |at: usize| text.text.floor_char_boundary(at);
        let start = if span.start.text == text.place {
            near(span.start.at)
        } else {
            0
        };
        let end = if span.end.text == text.place {
            near(span.end.at)
        } else {
            text.text.len()
        };
        (start < end).then_some(start..end)
    }

    /// The marks by the parts of the page that they are in. The numbers of texts only
    /// count until everything gets a new place.
    pub fn anchored(&self) -> Option<[(Id, usize); 2]> {
        let (from, to) = self.marks?;
        let find = |spot: Spot| Some((self.list.text(spot.text)?.source?, spot.at));
        Some([find(from)?, find(to)?])
    }

    pub fn spot_in(&self, (source, at): (Id, usize)) -> Option<Spot> {
        let text = self.list.text_of(source)?;
        let at = text.text.floor_char_boundary(at);
        Some(Spot {
            text: text.place,
            at,
        })
    }

    /// The place in the text that is closest to a point in the window. What is around
    /// the point counts first, so that nobody marks another column.
    pub fn spot_at(&self, x: i32, y: i32) -> Option<Spot> {
        let tree = &self.document.as_ref()?.tree;
        let around: BTreeMap<Id, usize> = self.around(x, y).into_iter().zip(0..).collect();
        let mut known = (None, 0);
        let mut best: Option<((usize, i32, i32), i32, Line)> = None;
        for (item, line) in self.list.lines() {
            let y = y + self.scroll - item.hold.shift(self.scroll);
            let area = match &item.clip {
                Some(clip) => item.area.overlap(&clip.area),
                None => item.area,
            };
            if area.is_empty() {
                continue;
            }
            let node = line.item.node;
            if known.0 != Some(node) {
                let mut nodes = tree.around_shown(node);
                let level = nodes.find_map(|id| around.get(&id).copied());
                known = (Some(node), level.unwrap_or(usize::MAX));
            }
            let away = |place: i32, start: i32, end: i32| {
                if place < start {
                    start - place
                } else {
                    (place - end + 1).max(0)
                }
            };
            let down = away(y, area.y, area.bottom());
            let along = away(x, area.x, area.right());
            let rank = (known.1, down, along);
            if best.is_none_or(|(least, ..)| rank < least) {
                best = Some((rank, x - item.area.x, line));
            }
        }
        let (_, x, line) = best?;
        Some(Spot {
            text: line.item.place,
            at: line.place_at(x),
        })
    }

    /// Everything that gets marked together with a place.
    pub fn unit_at(&self, spot: Spot, step: Step) -> (Spot, Spot) {
        let alone = (spot, spot);
        let Some(text) = self.list.text(spot.text) else {
            return alone;
        };
        match step {
            Step::Letter => alone,
            Step::Word => {
                let at = text.text.floor_char_boundary(spot.at);
                let word = word_around(&text.text, at);
                let with = |at: usize| Spot { at, ..spot };
                (with(word.start), with(word.end))
            }
            Step::Block => self.block_of(text).unwrap_or(alone),
        }
    }

    /// All text in the block around one.
    fn block_of(&self, text: &TextItem) -> Option<(Spot, Spot)> {
        let tree = &self.document.as_ref()?.tree;
        let is_block = |id: &Id| {
            let style = self.styles.get(*id);
            style.is_some_and(|style| !matches!(style.display, Display::Inline | Display::Contents))
        };
        let block = tree.around_shown(text.node).find(is_block)?;
        self.ends_of(block)
    }

    /// Where the text in an element starts and ends.
    pub fn ends_of(&self, node: Id) -> Option<(Spot, Spot)> {
        let tree = &self.document.as_ref()?.tree;
        let is_inside = |text: &&TextItem| {
            let source = text.source.unwrap_or(text.node);
            tree.around_shown(source).any(|id| id == node)
        };
        let ends = self.list.texts().filter(is_inside).map(|text| {
            let spot = |at: usize| Spot {
                text: text.place,
                at,
            };
            (spot(0), spot(text.text.len()))
        });
        ends.reduce(|one, two| (one.0.min(two.0), one.1.max(two.1)))
    }

    pub fn mark_all(&mut self) {
        self.marks = self.ends_of(crate::pages::tree::TOP);
    }

    /// What is marked, as text with lines.
    pub fn marked_text(&self) -> String {
        let mut texts: BTreeMap<Id, (&TextItem, Range<usize>)> = BTreeMap::new();
        for text in self.list.texts() {
            if let Some((source, range)) = text.source.zip(self.marked_in(text)) {
                texts.insert(source, (text, range));
            }
        }
        let Some(document) = self.document.as_ref().filter(|_| !texts.is_empty()) else {
            return String::new();
        };
        let mut writer = Writer {
            tree: &document.tree,
            styles: &self.styles,
            texts,
            text: String::new(),
            lines: 0,
            tabs: 0,
            is_fresh: false,
        };
        writer.add(crate::pages::tree::TOP, false, 0);
        writer.text
    }
}

/// Writes down what is marked. Lines and tabs wait until there is more text.
struct Writer<'a> {
    tree: &'a Tree,
    styles: &'a Styles,
    texts: BTreeMap<Id, (&'a TextItem, Range<usize>)>,
    text: String,
    lines: usize,
    tabs: usize,
    /// A cell of a table just started.
    is_fresh: bool,
}

impl Writer<'_> {
    fn end_line(&mut self, count: usize) {
        if !self.is_fresh {
            self.lines = self.lines.max(count);
            self.tabs = 0;
        }
    }

    fn write(&mut self, text: &str) {
        if !self.text.is_empty() {
            if self.lines + self.tabs > 0 {
                self.text.truncate(self.text.trim_end_matches(' ').len());
            }
            self.text.extend(core::iter::repeat_n('\n', self.lines));
            self.text.extend(core::iter::repeat_n('\t', self.tabs));
        }
        (self.lines, self.tabs, self.is_fresh) = (0, 0, false);
        // Some spaces only are special so that no line ends there.
        let letters = text.chars().filter(|c| *c != '\u{200B}');
        self.text
            .extend(letters.map(|c| if c == '\u{A0}' { ' ' } else { c }));
    }

    /// Adds everything in a node. `is_member` says whether what is in it goes next to
    /// or below each other, like the parts of a menu.
    fn add(&mut self, node: Id, is_member: bool, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let tree = self.tree;
        for child in tree.shown(node) {
            match &tree.nodes[child].content {
                Content::Text(_) => {
                    if let Some((text, range)) = self.texts.remove(&child) {
                        let mut shown = &text.text[range];
                        // Spaces around fields and pictures are not a part of the line.
                        let is_start = self.lines + self.tabs > 0 || self.text.is_empty();
                        if is_start && text.style.text.white_space.joins {
                            shown = shown.trim_start_matches(' ');
                        }
                        if !shown.is_empty() {
                            self.write(shown);
                        }
                    }
                }
                Content::Element(element) if element.is("br") => self.lines += 1,
                Content::Element(element) => {
                    let Some(style) = self.styles.get(child) else {
                        continue;
                    };
                    let has_members = matches!(
                        style.display,
                        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
                    );
                    if style.display == Display::Cell {
                        let (lines, count) = (self.lines, self.text.len());
                        self.is_fresh = true;
                        self.add(child, false, depth + 1);
                        // The next one starts in the same line.
                        self.lines = if self.text.len() == count { lines } else { 0 };
                        self.is_fresh = false;
                        self.tabs += 1;
                        continue;
                    }
                    let is_apart = ["p", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "blockquote"];
                    let count = match style.display {
                        _ if is_apart.iter().any(|name| element.is(name)) => 2,
                        Display::Contents => 0,
                        display if display.is_inline() && !is_member => 0,
                        _ => 1,
                    };
                    if count > 0 {
                        self.end_line(count);
                    }
                    self.add(child, has_members, depth + 1);
                    if count > 0 {
                        self.end_line(count);
                    }
                }
                _ => {}
            }
        }
    }
}
