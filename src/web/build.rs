//! Makes a page out of HTML, by going through its tags once.

use super::address::Address;
use super::fields::Taking;
use super::html::{self, Tag, Token, Tokens};
use super::menus::join_menus;
use super::page::{Block, Kind, Page, PictureLink, Span};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// How what comes next looks. Every open tag remembers the one from before it.
#[derive(Clone, Copy, Default)]
pub struct State {
    is_bold: bool,
    is_mono: bool,
    has_lines: bool,
    pub is_hidden: bool,
    level: u8,
    indent: i32,
    link: Option<usize>,
}

/// More tags inside of each other than this are a mistake.
const DEEPEST: usize = 512;
const MOST_INDENT: i32 = 8;

/// What a block needs to know from when its text started.
struct Start {
    kind: Kind,
    indent: i32,
    mark: String,
    has_gap: bool,
}

pub struct Builder<'a> {
    pub page: Page,
    pub base: Address,
    pub state: State,
    open: Vec<(&'a str, State)>,
    /// The number of the last entry, for lists that have numbers.
    lists: Vec<Option<u32>>,
    spans: Vec<Span>,
    /// There if `spans` has some text.
    start: Option<Start>,
    /// The next text goes into a block of its own.
    must_end: bool,
    mark: String,
    has_gap: bool,
    is_title: bool,
    /// There was a cell in this row already.
    is_in_row: bool,
    /// A place in `Page::forms`.
    pub form: Option<usize>,
    pub taking: Option<Taking>,
    /// For buttons without a text.
    pub button_name: String,
}

/// Tags that never have an end.
const ALONE: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
/// Tags that start and end a line.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "thead",
    "tr",
    "ul",
];
/// Those of them that have more room around them.
const APART: &[&str] = &[
    "article",
    "blockquote",
    "dl",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
];
/// Tags whose content is not for reading.
const HIDDEN: &[&str] = &[
    "audio", "canvas", "datalist", "iframe", "math", "object", "script", "select", "style", "svg",
    "template", "textarea", "video",
];
/// Classes that many pages use for text that only programs read aloud.
const HIDDEN_CLASSES: &[&str] = &["sr-only", "visually-hidden", "screen-reader-text"];

pub fn read(text: &str, address: &Address) -> Page {
    let mut builder = Builder {
        page: Page::default(),
        base: address.clone(),
        state: State::default(),
        open: Vec::new(),
        lists: Vec::new(),
        spans: Vec::new(),
        start: None,
        must_end: false,
        mark: String::new(),
        has_gap: false,
        is_title: false,
        is_in_row: false,
        form: None,
        taking: None,
        button_name: String::new(),
    };
    for token in Tokens::new(text) {
        match token {
            Token::Text(text) => builder.add_text(text),
            Token::Open(tag) => builder.open(&tag),
            Token::Close(name) => builder.close(name),
        }
    }
    builder.end_field();
    builder.end_block();
    let main = builder.page.main;
    builder.page.main = main.filter(|&main| main < builder.page.blocks.len());
    join_menus(&mut builder.page);
    builder.page
}

pub fn is_one_of(name: &str, names: &[&str]) -> bool {
    names.iter().any(|one| one.eq_ignore_ascii_case(name))
}

/// Has the page hidden this itself?
pub fn is_hidden(tag: &Tag) -> bool {
    tag.get("hidden").is_some()
        || tag.get("style").is_some_and(|style| {
            let style = style.replace(' ', "").to_ascii_lowercase();
            style.contains("display:none") || style.contains("visibility:hidden")
        })
        || tag.get("class").is_some_and(|class| {
            class
                .split_ascii_whitespace()
                .any(|class| is_one_of(class, HIDDEN_CLASSES))
        })
}

impl<'a> Builder<'a> {
    fn add_text(&mut self, text: &str) {
        let text = html::decode(text);
        if self.is_title {
            self.page.title = html::words(&text).join(" ");
            return;
        }
        if self.take_text(&text) || self.state.is_hidden {
            return;
        }
        if self.state.has_lines {
            self.push(&text.replace('\t', "    ").replace('\r', ""));
            return;
        }
        let mut clean = String::with_capacity(text.len());
        let mut after_space = self.spans.last().is_none_or(|span| {
            let end = span.text.chars().next_back();
            end.is_none_or(|c| c == ' ' || c == '\n')
        });
        for character in text.chars() {
            match character {
                // These only say where a word may break.
                '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}' => {}
                c if c.is_ascii_whitespace() => {
                    if !after_space {
                        clean.push(' ');
                    }
                    after_space = true;
                }
                c => {
                    clean.push(if c == '\u{A0}' { ' ' } else { c });
                    after_space = false;
                }
            }
        }
        self.push(&clean);
    }

    /// Adds text that is ready.
    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let is_blank = text.trim().is_empty();
        if self.must_end && is_blank && !self.state.has_lines {
            return;
        }
        self.start_block(is_blank);
        let State {
            is_bold,
            is_mono,
            link,
            ..
        } = self.state;
        if let Some(last) = self.spans.last_mut()
            && last.field.is_none()
            && (last.is_bold, last.is_mono, last.link) == (is_bold, is_mono, link)
        {
            last.text.push_str(text);
            return;
        }
        self.spans.push(Span {
            text: text.to_string(),
            is_bold,
            is_mono,
            link,
            field: None,
        });
    }

    pub fn push_field(&mut self, place: usize) {
        self.start_block(false);
        self.spans.push(Span {
            text: String::new(),
            is_bold: false,
            is_mono: false,
            link: None,
            field: Some(place),
        });
    }

    /// Ends the block before, if it has to, and starts one if there is something
    /// for it.
    fn start_block(&mut self, is_blank: bool) {
        if self.must_end {
            self.end_block();
        }
        if self.start.is_none() && !is_blank {
            self.start = Some(Start {
                kind: if self.state.has_lines {
                    Kind::Lines
                } else {
                    Kind::Text(self.state.level)
                },
                indent: self.state.indent.min(MOST_INDENT),
                mark: core::mem::take(&mut self.mark),
                has_gap: core::mem::take(&mut self.has_gap),
            });
        }
    }

    fn end_block(&mut self) {
        self.must_end = false;
        let spans = core::mem::take(&mut self.spans);
        if let Some(start) = self.start.take() {
            self.page.blocks.push(Block {
                kind: start.kind,
                indent: start.indent,
                mark: start.mark,
                spans,
                has_gap: start.has_gap,
            });
        }
    }

    /// Adds something that is not text.
    fn add_block(&mut self, kind: Kind) {
        self.end_block();
        self.page.blocks.push(Block {
            kind,
            indent: self.state.indent.min(MOST_INDENT),
            mark: core::mem::take(&mut self.mark),
            spans: Vec::new(),
            has_gap: core::mem::take(&mut self.has_gap),
        });
    }

    /// The place that the next text will have.
    fn next_place(&self) -> usize {
        self.page.blocks.len() + usize::from(self.start.is_some() && self.must_end)
    }

    fn open(&mut self, tag: &Tag<'a>) {
        let name = tag.name;
        let is = |names: &[&str]| is_one_of(name, names);
        // Many pages leave out where these end.
        if is(&["li"]) {
            self.close_inside(&["li"], &["ul", "ol"]);
        } else if is(&["dt", "dd"]) {
            self.close_inside(&["dt", "dd"], &["dl"]);
        } else if is(&["tr"]) {
            self.close_inside(&["tr"], &["table"]);
        } else if is(&["td", "th"]) {
            self.close_inside(&["td", "th"], &["tr", "table"]);
        }
        if is(&["form"]) {
            self.end_field();
            self.open_form(tag);
        }
        if self.open_field(tag) {
            return;
        }
        if is(BLOCKS) && self.taking.is_none() {
            self.close_inside(&["p"], &["td", "th", "li", "div", "blockquote", "button"]);
            self.must_end = true;
            self.has_gap |= is(APART);
        }
        let is_main = is(&["main"]) || tag.get("role").is_some_and(|role| role == "main");
        if is_main && self.page.main.is_none() {
            self.page.main = Some(self.next_place());
        }
        if let Some(part) = tag
            .get("id")
            .or_else(|| tag.get("name").filter(|_| is(&["a"])))
            && !self.state.is_hidden
        {
            let place = self.next_place();
            self.page.parts.push((part.into_owned(), place));
        }
        if is(ALONE) {
            self.add_alone(tag);
            return;
        }
        if is(&["title"]) {
            // Pictures in a page can have titles too.
            self.is_title = self.page.title.is_empty() && !self.state.is_hidden;
        }
        if self.open.len() < DEEPEST {
            self.open.push((name, self.state));
        }
        self.change_state(tag);
    }

    fn change_state(&mut self, tag: &Tag<'a>) {
        let name = tag.name.to_ascii_lowercase();
        let state = &mut self.state;
        state.is_hidden |= is_one_of(&name, HIDDEN) || is_hidden(tag);
        if state.is_hidden {
            return;
        }
        if name == "tr" {
            self.end_block();
        }
        // Cells of a table stand next to each other.
        if is_one_of(&name, &["td", "th"]) && self.start.is_some() && self.is_in_row {
            self.must_end = false;
            self.push("   ");
        }
        self.is_in_row = is_one_of(&name, &["td", "th"]) || self.is_in_row && name != "tr";
        let state = &mut self.state;
        match name.as_str() {
            "b" | "strong" | "th" | "dt" | "summary" => state.is_bold = true,
            "code" | "kbd" | "samp" | "tt" => state.is_mono = true,
            "pre" => (state.is_mono, state.has_lines) = (true, true),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                state.level = name.as_bytes()[1] - b'0';
                state.is_bold = true;
            }
            "blockquote" | "dd" => state.indent += 1,
            "ul" | "ol" => {
                state.indent += 1;
                let start = tag.get("start").and_then(|start| start.parse().ok());
                let before = start.unwrap_or(1u32).saturating_sub(1);
                self.lists.push((name == "ol").then_some(before));
            }
            "li" => {
                self.mark = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        *number = number.saturating_add(1);
                        format!("{number}.")
                    }
                    _ => "•".to_string(),
                };
            }
            "a" => {
                let link = tag.get("href").and_then(|link| self.base.join(&link));
                state.link = link.map(|link| {
                    self.page.links.push(link);
                    self.page.links.len() - 1
                });
            }
            "q" => self.push("“"),
            _ => {}
        }
    }

    fn add_alone(&mut self, tag: &Tag) {
        if tag.name.eq_ignore_ascii_case("input") {
            self.end_field();
            self.add_input(tag);
            return;
        }
        if self.state.is_hidden || is_hidden(tag) {
            return;
        }
        match tag.name.to_ascii_lowercase().as_str() {
            "br" => self.push("\n"),
            "hr" => self.add_block(Kind::Rule),
            "base" => {
                let base = tag.get("href").and_then(|base| self.base.join(&base));
                self.base = base.unwrap_or_else(|| self.base.clone());
            }
            "img" => self.add_picture(tag),
            _ => {}
        }
    }

    fn add_picture(&mut self, tag: &Tag) {
        let size = |name| {
            let size = tag.get(name)?;
            size.trim_end_matches("px").trim().parse::<i32>().ok()
        };
        let (width, height) = (size("width").unwrap_or(0), size("height").unwrap_or(0));
        let text = tag
            .get("alt")
            .map_or(String::new(), |text| text.into_owned());
        if self.take_text(&text) {
            return;
        }
        // Some pages only fill in the real address with a program.
        let names = ["data-src", "data-lazy-src", "src"];
        let source = names.iter().find_map(|name| tag.get(name));
        let address = source.and_then(|source| self.base.join(&source));
        // Tiny ones are icons in the text, or only count visitors.
        let is_tiny = |size| (1..=40).contains(&size);
        let Some(mut address) = address.filter(|_| !is_tiny(width) && !is_tiny(height)) else {
            self.push(&text);
            return;
        };
        // Nobody on the way may see or change what is on a secure page.
        if self.base.is_secure && !address.is_secure {
            address.is_secure = true;
            address.port = if address.port == 80 {
                443
            } else {
                address.port
            };
        }
        self.page.pictures.push(PictureLink {
            address,
            text,
            width: width.max(0),
            height: height.max(0),
            link: self.state.link,
        });
        let place = self.page.pictures.len() - 1;
        self.add_block(Kind::Picture(place));
    }

    fn close(&mut self, name: &str) {
        self.is_title = false;
        if name.eq_ignore_ascii_case("form") {
            self.close_field(name);
        }
        let found = self
            .open
            .iter()
            .rposition(|(open, _)| open.eq_ignore_ascii_case(name));
        if let Some(place) = found {
            self.close_from(place);
        }
    }

    /// Ends the last tag with one of the names, unless one of the others is open
    /// inside of it.
    fn close_inside(&mut self, names: &[&str], others: &[&str]) {
        let found = self
            .open
            .iter()
            .rposition(|(open, _)| is_one_of(open, names) || is_one_of(open, others));
        if let Some(place) = found.filter(|&place| is_one_of(self.open[place].0, names)) {
            self.close_from(place);
        }
    }

    /// Ends a tag and all that are still open in it.
    fn close_from(&mut self, place: usize) {
        while self.open.len() > place {
            let Some((name, before)) = self.open.pop() else {
                return;
            };
            // The end of a form can be somewhere else, as many pages mix them with
            // tables in wrong ways.
            if !name.eq_ignore_ascii_case("form") {
                self.close_field(name);
            }
            if is_one_of(name, BLOCKS) && self.taking.is_none() {
                self.must_end = true;
                self.has_gap |= is_one_of(name, APART);
            }
            if !self.state.is_hidden {
                if name.eq_ignore_ascii_case("q") {
                    self.push("”");
                }
                if is_one_of(name, &["ul", "ol"]) {
                    self.lists.pop();
                }
                if name.eq_ignore_ascii_case("li") {
                    self.mark.clear();
                }
            }
            self.state = before;
        }
    }
}
