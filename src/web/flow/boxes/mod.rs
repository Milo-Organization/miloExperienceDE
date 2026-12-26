//! Turns a page with styles into boxes, which is what gets a place later. Text
//! next to blocks gets a box of its own, and what is hidden has none.

mod spaces;
use spaces::clean;

use crate::css::cascade::Styles;
use crate::css::select::Part;
use crate::css::style::{Display, Generated, Image, Mark, Position, Side, Style, Transform};
use crate::pages::tree::{Content, Id, Tree};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

pub type BoxId = usize;

/// One part of lines of text.
#[derive(Clone)]
pub enum Item {
    Text(Rc<TextItem>),
    /// Where an element in a line starts and ends.
    Open(BoxId),
    Close(BoxId),
    /// A picture, a button and the like.
    Thing(BoxId),
    Float(BoxId),
    Loose(BoxId),
    /// The next line starts here, maybe below what floats.
    Break(Side),
}

#[derive(Debug)]
pub struct TextItem {
    /// Ready to be shown, with single spaces.
    pub text: Arc<str>,
    pub style: Arc<Style>,
    /// The element that it is in.
    pub node: Id,
    /// The part of the page that it shows. What only rules write has none.
    pub source: Option<Id>,
    /// How many texts of the page come before it.
    pub place: usize,
}

impl TextItem {
    /// The same with other characters.
    fn with(&self, text: &str) -> Self {
        Self {
            text: text.into(),
            style: self.style.clone(),
            node: self.node,
            source: self.source,
            place: self.place,
        }
    }
}

/// Something that the page does not draw itself.
#[derive(Clone)]
pub enum Thing {
    /// A picture with its address.
    Picture(Arc<str>),
    /// A field of a form.
    Field(Id),
    /// A drawing in the page itself.
    Drawing(Id),
    /// Something that plays, with its controls.
    Sound(Id),
    /// A film, or the picture that stands for it.
    Film(Id),
    /// Films and the like, which cannot be shown.
    Empty,
}

pub enum Kind {
    Blocks(Vec<BoxId>),
    Lines(Vec<Item>),
    Flex(Vec<BoxId>),
    Grid(Vec<BoxId>),
    /// Everything right in the table, such as groups of rows.
    Table(Vec<BoxId>),
    Thing(Thing),
}

/// What is in front of an entry of a list.
#[derive(Clone, Debug)]
pub enum Bullet {
    Shape(Mark),
    Text(Arc<str>),
}

pub struct Block {
    pub style: Arc<Style>,
    /// Where it comes from. Some boxes are only there to hold others.
    pub node: Option<Id>,
    pub kind: Kind,
    pub bullet: Option<Bullet>,
    /// The content goes in the middle if there is too much room, as in buttons.
    pub is_button: bool,
}

/// What is known about pictures.
pub trait Pictures {
    /// The size in pixels. Nothing if it is not there yet, or if it never will be.
    fn size(&self, address: &str) -> Option<(i32, i32)>;
    fn has_failed(&self, address: &str) -> bool;
    /// The address of the picture that an element shows.
    fn of(&self, id: Id) -> Option<Arc<str>>;
    /// The size of the film that an element shows.
    fn film(&self, id: Id) -> Option<(i32, i32)>;
}

pub struct Builder<'a> {
    pub tree: &'a Tree,
    pub styles: &'a Styles,
    pub pictures: &'a dyn Pictures,
    pub blocks: Vec<Block>,
    /// How many texts there are so far.
    pub texts: usize,
}

/// A child of a box, before it is clear what they need together.
enum Child {
    Item(Item),
    Block(BoxId),
}

const DEEPEST: usize = 250;

impl Builder<'_> {
    /// Makes the box of the whole page. Everything else is in it.
    pub fn page(&mut self) -> Option<BoxId> {
        let root = self.tree.children(crate::pages::tree::TOP);
        let root = root.filter(|&id| self.tree.element(id).is_some()).last()?;
        let style = self.styles.get(root)?.clone();
        self.block(root, &style, 0)
    }

    fn add(&mut self, style: Arc<Style>, node: Option<Id>, kind: Kind) -> BoxId {
        self.blocks.push(Block {
            style,
            node,
            kind,
            bullet: None,
            is_button: false,
        });
        self.blocks.len() - 1
    }

    /// Makes the box of an element with everything in it.
    fn block(&mut self, id: Id, style: &Arc<Style>, depth: usize) -> Option<BoxId> {
        if let Some(thing) = self.thing(id) {
            return Some(self.add(style.clone(), Some(id), Kind::Thing(thing)));
        }
        let mut children = Vec::new();
        self.children(id, style, depth + 1, &mut children);
        let mut style = style.clone();
        let is_page = self.tree.is(id, "html") || self.tree.is(id, "body");
        if is_page && style.is_clipped() {
            // The window scrolls and not the page in it.
            Arc::make_mut(&mut style).overflow = Default::default();
        }
        Some(self.finish(children, style, Some(id)))
    }

    /// Finds the box for some children, and puts them into it.
    fn finish(&mut self, children: Vec<Child>, style: Arc<Style>, node: Option<Id>) -> BoxId {
        let kind = match style.display {
            Display::Flex | Display::InlineFlex => Kind::Flex(self.members(children, &style)),
            Display::Grid | Display::InlineGrid => Kind::Grid(self.members(children, &style)),
            Display::Table | Display::InlineTable | Display::Rows | Display::Row => {
                Kind::Table(self.members(children, &style))
            }
            _ => self.flow(children, &style),
        };
        let is_entry = style.display == Display::ListItem;
        let bullet = node
            .filter(|_| is_entry)
            .and_then(|id| self.bullet(id, &style));
        let is_button = node.is_some_and(|id| self.tree.is(id, "button"));
        let place = self.add(style.clone(), node, kind);
        let block = &mut self.blocks[place];
        block.is_button = is_button;
        match (&mut block.kind, bullet) {
            (Kind::Lines(items), Some(bullet)) if style.text.mark_inside => {
                let text = match &bullet {
                    Bullet::Text(text) => format!("{text} "),
                    Bullet::Shape(_) => String::from("• "),
                };
                let text = TextItem {
                    text: text.into(),
                    style: style.clone(),
                    node: node.unwrap_or(0),
                    source: None,
                    place: 0,
                };
                items.insert(0, Item::Text(Rc::new(text)));
            }
            (_, bullet) => block.bullet = bullet,
        }
        place
    }

    /// Lines if there is only text, or blocks below each other.
    fn flow(&mut self, children: Vec<Child>, style: &Arc<Style>) -> Kind {
        let is_plain = children.iter().all(|child| matches!(child, Child::Item(_)));
        if is_plain {
            let items = children.into_iter().filter_map(|child| match child {
                Child::Item(item) => Some(item),
                Child::Block(_) => None,
            });
            let items = clean(items.collect());
            if has_content(&items) {
                return Kind::Lines(items);
            }
            return Kind::Blocks(items.iter().filter_map(aside).collect());
        }
        Kind::Blocks(self.members(children, style))
    }

    /// Gives text between blocks a box of its own.
    fn members(&mut self, children: Vec<Child>, around: &Arc<Style>) -> Vec<BoxId> {
        let mut result = Vec::new();
        let mut items = Vec::new();
        for child in children {
            match child {
                Child::Item(item) => items.push(item),
                Child::Block(block) => {
                    self.wrap(&mut items, around, &mut result);
                    result.push(block);
                }
            }
        }
        self.wrap(&mut items, around, &mut result);
        result
    }

    fn wrap(&mut self, items: &mut Vec<Item>, around: &Arc<Style>, to: &mut Vec<BoxId>) {
        let items = clean(core::mem::take(items));
        if !has_content(&items) {
            to.extend(items.iter().filter_map(aside));
            return;
        }
        let mut style = Style::within(&around.text);
        style.display = Display::Block;
        if !matches!(around.display, Display::Block | Display::ListItem) {
            style.text.indent = Default::default();
        }
        // Dots at the end of lines are up to the box around them.
        let is_flow = !matches!(around.display, Display::Flex | Display::Grid);
        style.has_dots = around.has_dots && is_flow;
        to.push(self.add(Arc::new(style), None, Kind::Lines(items)));
    }

    fn children(&mut self, id: Id, style: &Arc<Style>, depth: usize, to: &mut Vec<Child>) {
        if depth > DEEPEST {
            return;
        }
        self.written(id, Part::Before, to);
        if self.tree.is(id, "input") {
            // Buttons of this kind have their text in an attribute.
            let element = self.tree.element(id);
            let value = element.and_then(|element| {
                let usual = match element
                    .get("type")
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "submit" => "Submit",
                    "reset" => "Reset",
                    _ => "",
                };
                element.get("value").or(Some(usual))
            });
            self.text(value.unwrap_or(""), style, (id, None), to);
        }
        let tree = self.tree;
        // Text right in something that can be opened has no style of its own.
        let is_closed = tree
            .element(id)
            .is_some_and(|e| e.is("details") && !e.has("open"));
        for child in tree.shown(id) {
            if is_closed && !tree.is(child, "summary") {
                continue;
            }
            match &tree.nodes[child].content {
                Content::Text(text) => self.text(text, style, (id, Some(child)), to),
                Content::Element(_) => {
                    if let Some(style) = self.styles.get(child) {
                        let style = style.clone();
                        self.child(child, style, depth, to);
                    }
                }
                _ => {}
            }
        }
        self.written(id, Part::After, to);
    }

    fn child(&mut self, id: Id, style: Arc<Style>, depth: usize, to: &mut Vec<Child>) {
        if self.tree.is(id, "br") && style.display != Display::None {
            to.push(Child::Item(Item::Break(style.clear)));
            return;
        }
        if self.tree.is(id, "wbr") {
            self.text("\u{200B}", &style, (id, None), to);
            return;
        }
        match style.display {
            Display::None | Display::Columns => return,
            Display::Contents => {
                self.children(id, &style, depth + 1, to);
                return;
            }
            Display::Inline if self.thing(id).is_none() => {
                let alt = self.alternative(id);
                let mut children = Vec::new();
                match alt {
                    Some(alt) => self.text(&alt, &style, (id, None), &mut children),
                    None => self.children(id, &style, depth + 1, &mut children),
                }
                self.inline(children, style, Some(id), to);
                return;
            }
            _ => {}
        }
        if let Some(alt) = self.alternative(id) {
            // Without the picture, its text gets shown instead.
            if !alt.is_empty() {
                let mut children = Vec::new();
                self.text(&alt, &style, (id, None), &mut children);
                let place = self.finish(children, style.clone(), Some(id));
                to.push(outer(place, &style));
            }
            return;
        }
        if let Some(place) = self.block(id, &style, depth) {
            to.push(outer(place, &style));
        }
    }

    /// Puts an element into the line, unless there are blocks in it.
    fn inline(
        &mut self,
        children: Vec<Child>,
        style: Arc<Style>,
        node: Option<Id>,
        to: &mut Vec<Child>,
    ) {
        let has_blocks = children
            .iter()
            .any(|child| matches!(child, Child::Block(_)));
        let has_loose = children
            .iter()
            .any(|child| matches!(child, Child::Item(Item::Loose(_))));
        if has_blocks || (has_loose && style.holds_loose()) {
            let mut style = (*style).clone();
            style.display = if has_blocks {
                Display::Block
            } else {
                Display::InlineBlock
            };
            let style = Arc::new(style);
            let place = self.finish(children, style.clone(), node);
            to.push(outer(place, &style));
            return;
        }
        let place = self.add(style, node, Kind::Lines(Vec::new()));
        to.push(Child::Item(Item::Open(place)));
        to.extend(children);
        to.push(Child::Item(Item::Close(place)));
    }

    /// Adds what the rules write before or after an element.
    fn written(&mut self, id: Id, part: Part, to: &mut Vec<Child>) {
        let Some(style) = self.styles.part(id, part).cloned() else {
            return;
        };
        let mut children = Vec::new();
        for one in style.content.iter().flatten() {
            match one {
                Generated::Text(text) => self.text(text, &style, (id, None), &mut children),
                Generated::Attribute(name) => {
                    let element = self.tree.element(id);
                    let value = element.and_then(|element| element.get_atom(*name));
                    self.text(value.unwrap_or(""), &style, (id, None), &mut children);
                }
                Generated::Image(Image::Address(address)) => {
                    let mut own = Style::within(&style.text);
                    own.display = Display::InlineBlock;
                    let thing = Kind::Thing(Thing::Picture(address.clone()));
                    let place = self.add(Arc::new(own), None, thing);
                    children.push(Child::Item(Item::Thing(place)));
                }
                Generated::Counter(_) => {
                    let number = format!("{}", self.number(id));
                    self.text(&number, &style, (id, None), &mut children);
                }
                Generated::Image(Image::Gradient(_)) => {}
            }
        }
        if style.display == Display::Inline {
            self.inline(children, style, None, to);
        } else {
            let place = self.finish(children, style.clone(), None);
            to.push(outer(place, &style));
        }
    }

    /// Adds text that is in an element, and maybe on the page itself.
    fn text(
        &mut self,
        text: &str,
        style: &Arc<Style>,
        (node, source): (Id, Option<Id>),
        to: &mut Vec<Child>,
    ) {
        // The characters of fonts with small pictures mean nothing elsewhere.
        let is_private = |c: char| matches!(c, '\u{E000}'..='\u{F8FF}');
        if text.is_empty() || style.text.is_icons || text.chars().any(is_private) {
            return;
        }
        let text = match style.text.transform {
            Transform::None => text.into(),
            Transform::Upper => text.to_uppercase().into(),
            Transform::Lower => text.to_lowercase().into(),
            Transform::Words => {
                let mut result = String::with_capacity(text.len());
                let mut is_start = true;
                for c in text.chars() {
                    if is_start && c.is_alphabetic() {
                        result.extend(c.to_uppercase());
                    } else {
                        result.push(c);
                    }
                    is_start = !c.is_alphanumeric() && c != '\'' && c != '’';
                }
                result.into()
            }
        };
        self.texts += 1;
        to.push(Child::Item(Item::Text(Rc::new(TextItem {
            text,
            style: style.clone(),
            node,
            source,
            place: self.texts,
        }))));
    }

    /// The text of a picture that will never be there.
    fn alternative(&self, id: Id) -> Option<String> {
        let element = self.tree.element(id)?;
        if !element.is("img") {
            return None;
        }
        let is_there = self
            .pictures
            .of(id)
            .is_some_and(|address| !self.pictures.has_failed(&address));
        (!is_there).then(|| element.get("alt").unwrap_or("").into())
    }

    fn thing(&self, id: Id) -> Option<Thing> {
        let element = self.tree.element(id)?;
        if element.is_drawing || element.is("svg") {
            return Some(Thing::Drawing(id));
        }
        if element.is("img") {
            return self.pictures.of(id).map(Thing::Picture);
        }
        if element.is("input") {
            let kind = element.get("type").unwrap_or("").to_ascii_lowercase();
            return match kind.as_str() {
                "submit" | "reset" | "button" => None,
                "image" => self.pictures.of(id).map(Thing::Picture),
                _ => Some(Thing::Field(id)),
            };
        }
        if element.is("select") || element.is("textarea") {
            return Some(Thing::Field(id));
        }
        if element.is("video") {
            return Some(Thing::Film(id));
        }
        if element.is("audio") {
            return Some(Thing::Sound(id));
        }
        let is_empty = ["iframe", "canvas", "object", "embed", "progress", "meter"];
        is_empty
            .iter()
            .any(|name| element.is(name))
            .then_some(Thing::Empty)
    }

    /// Which entry of its list this is.
    fn number(&self, id: Id) -> i32 {
        let whole = |id: Id, name: &str| {
            let value = self.tree.element(id)?.get(name)?;
            value.trim_ascii().parse::<i32>().ok()
        };
        let list = self.tree.nodes[id].parent;
        let mut count = 0;
        for before in core::iter::successors(Some(id), |&id| self.tree.element_before(id)) {
            if let Some(value) = whole(before, "value") {
                return value.saturating_add(count);
            }
            let style = self.styles.get(before);
            count += i32::from(style.is_some_and(|style| style.display == Display::ListItem));
        }
        let first = list.and_then(|list| whole(list, "start")).unwrap_or(1);
        first.saturating_add(count - 1)
    }

    fn bullet(&self, id: Id, style: &Style) -> Option<Bullet> {
        let letters = |first: u8, mut number: i32| {
            let mut result = String::new();
            while number > 0 {
                number -= 1;
                result.insert(0, char::from(first + (number % 26) as u8));
                number /= 26;
            }
            result
        };
        let number = || self.number(id).max(0);
        if self.tree.is(id, "summary") {
            let parent = self.tree.nodes[id].parent;
            let details = parent.and_then(|parent| self.tree.element(parent));
            let is_open = details.is_some_and(|details| details.has("open"));
            return (style.text.mark != Mark::None)
                .then(|| Bullet::Text(if is_open { "–" } else { "+" }.into()));
        }
        let text = match style.text.mark {
            Mark::None => return None,
            mark @ (Mark::Disc | Mark::Circle | Mark::Square) => return Some(Bullet::Shape(mark)),
            Mark::Numbers => format!("{}.", self.number(id)),
            Mark::Letters => format!("{}.", letters(b'a', number())),
            Mark::BigLetters => format!("{}.", letters(b'A', number())),
            Mark::Roman => format!("{}.", roman(number()).to_lowercase()),
            Mark::BigRoman => format!("{}.", roman(number())),
        };
        Some(Bullet::Text(text.into()))
    }
}

fn roman(mut number: i32) -> String {
    const PARTS: [(i32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut result = String::new();
    if number > 3999 {
        return format!("{number}");
    }
    for (value, text) in PARTS {
        while number >= value {
            result.push_str(text);
            number -= value;
        }
    }
    result
}

/// How a finished box goes into the one around it.
fn outer(place: BoxId, style: &Style) -> Child {
    if matches!(style.position, Position::Absolute | Position::Fixed) {
        Child::Item(Item::Loose(place))
    } else if style.float != Side::None {
        Child::Item(Item::Float(place))
    } else if style.display.is_inline() {
        Child::Item(Item::Thing(place))
    } else {
        Child::Block(place)
    }
}

/// Boxes that are not part of the text that they are in.
fn aside(item: &Item) -> Option<BoxId> {
    match item {
        Item::Float(place) | Item::Loose(place) => Some(*place),
        _ => None,
    }
}

fn has_content(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Text(text) => !text.text.is_empty(),
        Item::Thing(_) | Item::Break(_) => true,
        // Empty elements only matter if they are at least a bit wide, which
        // they rarely are.
        Item::Open(_) | Item::Close(_) | Item::Float(_) | Item::Loose(_) => false,
    })
}
