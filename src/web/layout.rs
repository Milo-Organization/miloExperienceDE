//! Decides where everything on a page goes, for a width.

use super::form::{self, Field};
use super::page::{Block, Kind, Page, Span};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::drawing::Area;
use uno::text::{self, Font, Style};
use uno::widgets::{Button, Kind as ButtonKind};

/// Longer lines are hard to read.
pub const WIDEST: i32 = 760;
const SIDE: i32 = 28;
const TOP: i32 = 20;
const INDENT: i32 = 26;
const GAP: i32 = 14;
/// Around text that has its own lines.
const PADDING: i32 = 12;

/// Pages can claim any size for their pictures.
const TALLEST: i32 = 8192;
/// Whatever comes after this is not worth scrolling to, and all numbers fit.
const LONGEST: i32 = 1 << 30;

const TEXT: i32 = 16;
const FIELD: i32 = 36;
/// Between a field and what is next to it.
const FIELD_GAP: i32 = 8;
/// The sizes of the headings.
const HEADINGS: [i32; 6] = [30, 24, 20, 18, 16, 15];

pub enum Content {
    /// Text on one line.
    Text {
        text: String,
        style: Style,
    },
    /// The background of text with its own lines.
    Back,
    Rule,
    /// A place in `Page::pictures`.
    Picture(usize),
    /// A place in `Page::fields`.
    Field(usize),
}

pub struct Piece {
    pub area: Area,
    pub content: Content,
    pub link: Option<usize>,
}

#[derive(Default)]
pub struct Layout {
    /// From top to bottom.
    pub pieces: Vec<Piece>,
    pub height: i32,
    /// Where each block starts.
    pub starts: Vec<i32>,
}

struct Writer<'a> {
    pieces: &'a mut Vec<Piece>,
    left: i32,
    right: i32,
    x: i32,
    y: i32,
    line_height: i32,
    /// The first piece of this line.
    first: usize,
}

impl Writer<'_> {
    fn end_line(&mut self) {
        self.y += self.line_height;
        self.x = self.left;
        self.first = self.pieces.len();
    }

    /// Adds text that fits on this line.
    fn add(&mut self, text: &str, width: i32, style: Style, link: Option<usize>) {
        let is_start = self.first == self.pieces.len();
        if !is_start
            && let Some(last) = self.pieces.last_mut()
            && let Content::Text {
                text: old,
                style: old_style,
            } = &mut last.content
            && (*old_style, last.link) == (style, link)
        {
            old.push_str(text);
            last.area.width += width;
        } else {
            let area = Area::new(self.x, self.y, width, self.line_height);
            let text = text.to_string();
            let content = Content::Text { text, style };
            self.pieces.push(Piece {
                area,
                content,
                link,
            });
        }
        self.x += width;
    }

    fn add_field(&mut self, place: usize, field: &Field) {
        let width = match &field.kind {
            form::Kind::Check | form::Kind::Radio => 24,
            form::Kind::Button => Button::new(&field.value, ButtonKind::Tonal).width(),
            form::Kind::Choice(options) => {
                let widths = options
                    .iter()
                    .map(|(text, _)| text::width(Style::BODY, text));
                widths.max().unwrap_or(0).clamp(40, 260) + 52
            }
            _ => 280,
        };
        if self.x > self.left && self.x + FIELD_GAP + width > self.right {
            self.end_line();
        }
        if self.x > self.left {
            self.x += FIELD_GAP;
        }
        let width = width.min(self.right - self.x).max(0);
        let y = self.y + (self.line_height - FIELD) / 2;
        self.pieces.push(Piece {
            area: Area::new(self.x, y, width, FIELD),
            content: Content::Field(place),
            link: None,
        });
        // An empty line would be no line.
        self.x += width.max(1) + FIELD_GAP;
    }

    fn add_span(&mut self, span: &Span, style: Style) {
        // Each part is a word with the spaces before it.
        let mut rest = span.text.as_str();
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix('\n') {
                self.end_line();
                rest = after;
                continue;
            }
            let start = rest.find(|c| c != ' ').unwrap_or(rest.len());
            let end = rest[start..].find([' ', '\n']).map(|end| start + end);
            let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
            rest = after;
            self.add_word(word, start, style, span.link);
        }
    }

    fn add_word(&mut self, word: &str, spaces: usize, style: Style, link: Option<usize>) {
        let width = text::width(style, word);
        if self.x + width <= self.right {
            return self.add(word, width, style, link);
        }
        let word = &word[spaces..];
        if word.is_empty() {
            return;
        }
        if self.x > self.left {
            self.end_line();
        }
        let width = text::width(style, word);
        if self.x + width <= self.right {
            return self.add(word, width, style, link);
        }
        // It does not even fit on its own line.
        let mut part = String::new();
        let mut used = 0;
        for character in word.chars() {
            let width = text::width(style, character.encode_utf8(&mut [0; 4]));
            if self.x + used + width > self.right && !part.is_empty() {
                self.add(&part, used, style, link);
                self.end_line();
                part.clear();
                used = 0;
            }
            part.push(character);
            used += width;
        }
        self.add(&part, used, style, link);
    }
}

fn style_of(kind: Kind, span: &Span) -> Style {
    let size = match kind {
        Kind::Text(level @ 1..=6) => HEADINGS[usize::from(level) - 1],
        _ => TEXT,
    };
    match (span.is_mono, span.is_bold) {
        (true, false) => Style::new(Font::Mono, size - 2),
        (true, true) => Style::new(Font::MonoBold, size - 2),
        (false, true) => Style::new(Font::Bold, size),
        (false, false) => Style::new(Font::Regular, size),
    }
}

/// The size for a picture, which never gets larger than it is.
fn fit(width: i32, height: i32, most: i32) -> (i32, i32) {
    if width <= most {
        return (width, height.min(TALLEST));
    }
    let height = i64::from(height) * i64::from(most) / i64::from(width.max(1));
    (most, height.clamp(1, i64::from(TALLEST)) as i32)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Unknown,
    /// The picture will never be there.
    None,
    Known(i32, i32),
}

/// `size_of` says how large the pictures are.
pub fn arrange(page: &Page, window: i32, size_of: impl Fn(usize) -> Size) -> Layout {
    let width = (window - 2 * SIDE).clamp(80, WIDEST);
    let left = ((window - width) / 2).max(0);
    let mut layout = Layout::default();
    let mut y = TOP;
    for (place, block) in page.blocks.iter().enumerate() {
        let is_heading = matches!(block.kind, Kind::Text(1..=6));
        if place > 0 {
            y += match () {
                () if is_heading => 2 * GAP,
                () if block.has_gap => GAP,
                () => 4,
            };
        }
        y = y.min(LONGEST);
        layout.starts.push(y);
        let left = left + (block.indent * INDENT).min(width / 2);
        let right = left.max((window + width) / 2);
        y = arrange_block(page, block, &mut layout.pieces, (left, right, y), &size_of);
    }
    layout.height = y + 2 * TOP;
    layout
}

fn arrange_block(
    page: &Page,
    block: &Block,
    pieces: &mut Vec<Piece>,
    (left, right, y): (i32, i32, i32),
    size_of: &impl Fn(usize) -> Size,
) -> i32 {
    match block.kind {
        Kind::Rule => {
            let area = Area::new(left, y + GAP, right - left, 1);
            pieces.push(Piece {
                area,
                content: Content::Rule,
                link: None,
            });
            y + 2 * GAP
        }
        Kind::Picture(place) => {
            let picture = &page.pictures[place];
            let said = (picture.width, picture.height);
            let has_said = said.0 > 0 && said.1 > 0;
            let line = if picture.text.is_empty() { 0 } else { 44 };
            let size = match size_of(place) {
                Size::Known(width, height) if !has_said => (width, height),
                Size::Known(..) => said,
                Size::Unknown if has_said => said,
                // The text needs one line until the picture is there. Without a
                // text, there is still a piece, so that someone asks for it.
                Size::Unknown | Size::None => (right - left, line),
            };
            let (width, height) = fit(size.0, size.1, right - left);
            pieces.push(Piece {
                area: Area::new(left, y, width, height),
                content: Content::Picture(place),
                link: picture.link,
            });
            y + height
        }
        Kind::Text(_) | Kind::Lines => {
            let has_back = block.kind == Kind::Lines && block.has_gap;
            let padding = if has_back { PADDING } else { 0 };
            let back = pieces.len();
            if has_back {
                pieces.push(Piece {
                    area: Area::new(left, y, right - left, 0),
                    content: Content::Back,
                    link: None,
                });
            }
            let styles = block.spans.iter().map(|span| style_of(block.kind, span));
            let line_height = styles.map(|style| style.line_height() + 4).max();
            let has_field = block.spans.iter().any(|span| span.field.is_some());
            let least = if has_field { FIELD + 8 } else { 0 };
            let line_height = line_height.unwrap_or(0).max(least);
            let mut writer = Writer {
                first: pieces.len(),
                pieces,
                left: left + padding,
                right: right - padding,
                x: left + padding,
                y: y + padding,
                line_height,
            };
            if !block.mark.is_empty() {
                let style = Style::new(Font::Regular, TEXT);
                let width = text::width(style, &block.mark);
                writer.pieces.push(Piece {
                    area: Area::new(left - width - 8, y, width, line_height),
                    content: Content::Text {
                        text: block.mark.clone(),
                        style,
                    },
                    link: None,
                });
                writer.first = writer.pieces.len();
            }
            for span in &block.spans {
                match span.field {
                    Some(place) => writer.add_field(place, &page.fields[place]),
                    None => writer.add_span(span, style_of(block.kind, span)),
                }
            }
            if writer.x > writer.left {
                writer.end_line();
            }
            let end = writer.y + padding;
            if has_back {
                pieces[back].area.height = end - y;
            }
            end
        }
    }
}
