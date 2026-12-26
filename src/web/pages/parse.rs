//! Makes a tree out of HTML. Pages leave out many tags and mix up others, so
//! this fills in what is missing, roughly the way that all browsers do.

use super::html::{self, Tag, Token, Tokens};
use super::tree::{Atom, Attribute, Content, Element, Id, TOP, Tree, atom, small_atom};
use alloc::string::ToString;
use alloc::vec::Vec;

/// More tags inside of each other than this go next to each other.
const DEEPEST: usize = 200;

/// Tags that never have anything in them.
pub const ALONE: [Atom; 14] = [
    atom("area"),
    atom("base"),
    atom("br"),
    atom("col"),
    atom("embed"),
    atom("hr"),
    atom("img"),
    atom("input"),
    atom("link"),
    atom("meta"),
    atom("param"),
    atom("source"),
    atom("track"),
    atom("wbr"),
];
/// Tags that belong into the head, if they come before everything else.
const HEAD: [Atom; 9] = [
    atom("base"),
    atom("link"),
    atom("meta"),
    atom("title"),
    atom("style"),
    atom("script"),
    atom("noscript"),
    atom("template"),
    atom("bgsound"),
];
/// Tags that end a paragraph when they start.
const BLOCKS: [Atom; 32] = [
    atom("address"),
    atom("article"),
    atom("aside"),
    atom("blockquote"),
    atom("center"),
    atom("details"),
    atom("dialog"),
    atom("dir"),
    atom("div"),
    atom("dl"),
    atom("fieldset"),
    atom("figcaption"),
    atom("figure"),
    atom("footer"),
    atom("form"),
    atom("h1"),
    atom("h2"),
    atom("h3"),
    atom("h4"),
    atom("h5"),
    atom("h6"),
    atom("header"),
    atom("hr"),
    atom("main"),
    atom("menu"),
    atom("nav"),
    atom("ol"),
    atom("p"),
    atom("pre"),
    atom("section"),
    atom("table"),
    atom("ul"),
];
/// Tags that a missing end does not reach out of.
const WALLS: [Atom; 9] = [
    atom("td"),
    atom("th"),
    atom("table"),
    atom("caption"),
    atom("button"),
    atom("template"),
    atom("object"),
    atom("body"),
    atom("html"),
];
/// Parts of a table that hold rows.
const GROUPS: [Atom; 3] = [atom("tbody"), atom("thead"), atom("tfoot")];
const CELLS: [Atom; 2] = [atom("td"), atom("th")];
const HEADINGS: [Atom; 6] = [
    atom("h1"),
    atom("h2"),
    atom("h3"),
    atom("h4"),
    atom("h5"),
    atom("h6"),
];

struct Parser {
    tree: Tree,
    /// What is open, from the outside.
    open: Vec<(Atom, Id)>,
    head: Option<Id>,
    body: Option<Id>,
    /// How many drawings are open.
    drawings: usize,
    /// The form that new fields belong to.
    form: Option<Id>,
    owners: Vec<(Id, Id)>,
    /// Is it a whole page, and not something that a script reads?
    is_page: bool,
}

/// A tree, and which form each field belongs to.
pub struct Parsed {
    pub tree: Tree,
    pub owners: Vec<(Id, Id)>,
}

pub fn read(text: &str) -> Parsed {
    let mut parser = Parser {
        tree: Tree::default(),
        open: Vec::new(),
        head: None,
        body: None,
        drawings: 0,
        form: None,
        owners: Vec::new(),
        is_page: true,
    };
    for name in ["html", "head", "body", "tbody", "tr", "img", "p", "br"] {
        parser.tree.name(name);
    }
    let html = parser.tree.add(element(atom("html")));
    parser.tree.append(TOP, html);
    parser.open.push((atom("html"), html));
    parser.run(text);
    parser.need_body();
    Parsed {
        tree: parser.tree,
        owners: parser.owners,
    }
}

/// Reads a part of a page that goes into an element with a name. Returns a new
/// fragment with everything in it.
pub fn read_part(tree: &mut Tree, text: &str, around: Atom, is_drawing: bool, is_page: bool) -> Id {
    let fragment = tree.add(Content::Fragment);
    let is_drawing = is_drawing && around != atom("foreignobject");
    let mut parser = Parser {
        tree: core::mem::take(tree),
        open: Vec::from([(around, fragment)]),
        head: Some(fragment),
        body: Some(fragment),
        drawings: usize::from(is_drawing),
        form: None,
        owners: Vec::new(),
        is_page,
    };
    let has_tags = is_drawing || !html::RAW.iter().any(|&name| atom(name) == around);
    if has_tags {
        parser.run(text);
    } else {
        parser.add_text(text);
    }
    *tree = parser.tree;
    fragment
}

fn element(name: Atom) -> Content {
    Content::Element(Element::new(name, false))
}

/// Everything about a tag that is in the tag.
fn from_tag(tree: &mut Tree, tag: &Tag, name: Atom, is_drawing: bool) -> Element {
    let mut attributes: Vec<Attribute> = Vec::new();
    for (name, value) in tag.attributes() {
        let name = if is_drawing {
            tree.name(name)
        } else {
            tree.name(&name.to_ascii_lowercase())
        };
        if attributes.iter().all(|attribute| attribute.name != name) {
            attributes.push(Attribute {
                name,
                value: html::decode(value).into(),
            });
        }
    }
    let mut element = Element::new(name, is_drawing);
    element.attributes = attributes;
    element.refresh();
    element
}

impl Parser {
    fn run(&mut self, text: &str) {
        for token in Tokens::new(text) {
            match token {
                Token::Text(text) => self.add_text(text),
                Token::Open(tag) => self.start(&tag),
                Token::Close(name) => self.end(small_atom(name)),
                Token::Comment(text) => {
                    let id = self.tree.add(Content::Comment(text.to_string()));
                    self.tree.append(self.here(), id);
                }
            }
        }
    }

    fn here(&self) -> Id {
        self.open.last().map_or(TOP, |&(_, id)| id)
    }

    fn name_here(&self) -> Atom {
        self.open.last().map_or(0, |&(name, _)| name)
    }

    fn push(&mut self, name: Atom, content: Content) -> Id {
        let id = self.tree.add(content);
        self.put(id);
        self.open.push((name, id));
        id
    }

    /// Puts a new node where the page is now. Tables only have rows and cells in
    /// them, so everything else goes before the table.
    fn put(&mut self, id: Id) {
        let (is_blank, name) = match &self.tree.nodes[id].content {
            Content::Text(text) => (text.trim_ascii().is_empty(), 0),
            Content::Element(element) => (false, element.name),
            _ => return,
        };
        let here = self.name_here();
        let is_in_table = here == atom("table") || here == atom("tr") || GROUPS.contains(&here);
        const FINE: [Atom; 9] = [
            atom("tr"),
            atom("caption"),
            atom("colgroup"),
            atom("col"),
            atom("form"),
            atom("script"),
            atom("style"),
            atom("template"),
            atom("input"),
        ];
        let is_fine =
            is_blank || FINE.contains(&name) || GROUPS.contains(&name) || CELLS.contains(&name);
        if is_in_table && !is_fine {
            let table = self.open.iter().rev();
            let table = table.clone().find(|(name, _)| *name == atom("table"));
            if let Some(&(_, table)) = table {
                return self.tree.insert(table, id);
            }
        }
        self.tree.append(self.here(), id);
    }

    fn need_head(&mut self) {
        if self.head.is_none() {
            self.head = Some(self.push(atom("head"), element(atom("head"))));
        }
    }

    /// Ends the head, and starts the body if there is none.
    fn need_body(&mut self) {
        if self.body.is_none() {
            self.need_head();
            self.open.truncate(1);
            self.body = Some(self.push(atom("body"), element(atom("body"))));
        }
    }

    fn add_text(&mut self, text: &str) {
        let name = self.name_here();
        // What is for browsers without scripts stays text, because this one has them.
        let is_code = [atom("script"), atom("style"), atom("noscript")].contains(&name);
        let in_title = name == atom("title") || is_code;
        if self.body.is_none() && !in_title {
            if text.trim_ascii().is_empty() {
                return;
            }
            self.need_body();
        }
        let text = if is_code {
            text.to_string()
        } else {
            html::decode(text).into_owned()
        };
        // The first line of these can be empty, which means nothing.
        let is_first = self.tree.nodes[self.here()].first.is_none();
        let mut text = text;
        if is_first && (name == atom("pre") || name == atom("textarea")) {
            let start = text.len() - text.trim_start_matches('\r').len();
            if text[start..].starts_with('\n') {
                text.drain(..=start);
            }
        }
        // Text can come in several pieces.
        if let Some(last) = self.tree.nodes[self.here()].last
            && let Content::Text(old) = &mut self.tree.nodes[last].content
        {
            old.push_str(&text);
            return;
        }
        let id = self.tree.add(Content::Text(text));
        self.put(id);
    }

    /// Where the last open tag with one of the names is, if no wall is in between.
    fn find(&self, names: &[Atom], walls: &[Atom]) -> Option<usize> {
        for (place, (name, _)) in self.open.iter().enumerate().rev() {
            if names.contains(name) {
                return Some(place);
            }
            if walls.contains(name) {
                return None;
            }
        }
        None
    }

    fn close_from(&mut self, place: usize) {
        // The first two are the whole page.
        while self.open.len() > place.max(1) {
            let Some((name, _)) = self.open.pop() else {
                return;
            };
            if name == atom("svg") || name == atom("math") {
                self.drawings = self.drawings.saturating_sub(1);
            }
        }
    }

    /// Ends the last tag with one of the names, if there is one.
    fn close(&mut self, names: &[Atom], walls: &[Atom]) {
        if let Some(place) = self.find(names, walls) {
            self.close_from(place);
        }
    }

    /// Ends what has to be over when a tag starts, and starts what it has to be in.
    fn prepare(&mut self, name: Atom) {
        const TABLE: [Atom; 3] = [atom("table"), atom("template"), atom("html")];
        if BLOCKS.contains(&name) {
            self.close(&[atom("p")], &WALLS);
        }
        if HEADINGS.contains(&name) && HEADINGS.contains(&self.name_here()) {
            self.open.pop();
        } else if name == atom("li") {
            const LISTS: [Atom; 3] = [atom("ul"), atom("ol"), atom("menu")];
            let walls: Vec<Atom> = WALLS.iter().chain(&LISTS).copied().collect();
            self.close(&[name], &walls);
        } else if name == atom("dt") || name == atom("dd") {
            let walls: Vec<Atom> = WALLS.iter().copied().chain([atom("dl")]).collect();
            self.close(&[atom("dt"), atom("dd")], &walls);
        } else if name == atom("option") || name == atom("optgroup") {
            let ends = [atom("option"), name];
            self.close(&ends, &[atom("select"), atom("datalist"), atom("body")]);
        } else if name == atom("a") {
            self.close(&[name], &WALLS);
        } else if name == atom("button") {
            self.close(&[name], &[atom("body")]);
        } else if GROUPS.contains(&name) || name == atom("caption") || name == atom("colgroup") {
            self.close_to(atom("table"), &TABLE);
        } else if name == atom("tr") {
            if self.find(&GROUPS, &TABLE).is_some() {
                self.close(&[name], &GROUPS);
            } else {
                self.close_to(atom("table"), &TABLE);
            }
            if self.name_here() == atom("table") {
                self.push(atom("tbody"), element(atom("tbody")));
            }
        } else if CELLS.contains(&name) {
            self.close(&CELLS, &[atom("tr"), atom("table"), atom("html")]);
            if self.name_here() == atom("table") {
                self.push(atom("tbody"), element(atom("tbody")));
            }
            if GROUPS.contains(&self.name_here()) {
                self.push(atom("tr"), element(atom("tr")));
            }
        }
    }

    /// Ends everything in the last open tag with a name.
    fn close_to(&mut self, name: Atom, walls: &[Atom]) {
        if let Some(place) = self.find(&[name], walls) {
            self.close_from(place + 1);
        }
    }

    fn start(&mut self, tag: &Tag) {
        let mut name = small_atom(tag.name);
        if name == atom("html") || name == atom("body") || name == atom("head") {
            return self.start_page(tag, name);
        }
        if self.drawings > 0 {
            // Some of these mean that someone forgot to end the drawing.
            let is_page = BLOCKS.contains(&name) && self.name_here() != atom("foreignobject");
            if is_page {
                self.close(&[atom("svg"), atom("math")], &[]);
            }
        }
        if self.body.is_none() {
            if HEAD.contains(&name) {
                self.need_head();
            } else {
                self.need_body();
            }
        }
        if name == atom("image") && self.drawings == 0 {
            name = atom("img");
        } else if self.drawings > 0 {
            self.tree.name(tag.name);
        } else {
            self.tree.name(&tag.name.to_ascii_lowercase());
        }
        if self.drawings == 0 {
            self.prepare(name);
        }
        let is_drawing = self.drawings > 0 || name == atom("svg") || name == atom("math");
        let element = from_tag(&mut self.tree, tag, name, is_drawing);
        let shown = element.get("shadowrootmode").is_some();
        let id = self.tree.add(Content::Element(element));
        if name == atom("template") {
            return self.start_template(id, shown);
        }
        self.put(id);
        if name == atom("form") {
            self.form = Some(id);
        } else if let Some(form) = self.form {
            const FIELDS: [Atom; 4] = [
                atom("input"),
                atom("button"),
                atom("select"),
                atom("textarea"),
            ];
            if FIELDS.contains(&name) {
                self.owners.push((id, form));
            }
        }
        if ALONE.contains(&name) || is_drawing && tag.ends_itself() {
            return;
        }
        if name == atom("svg") || name == atom("math") {
            self.drawings += 1;
        }
        if self.open.len() < DEEPEST {
            self.open.push((name, id));
        }
    }

    /// What is in a template is not on the page. It can also be what the element
    /// around it shows.
    fn start_template(&mut self, id: Id, is_shown: bool) {
        let here = self.here();
        let can_show = self.is_page && self.tree.element(here).is_some();
        let fragment = self.tree.add(Content::Fragment);
        if is_shown && can_show && self.tree.nodes[here].own.is_none() {
            self.tree.nodes[here].own = Some(fragment);
            self.tree.nodes[fragment].host = Some(here);
        } else {
            self.tree.nodes[id].own = Some(fragment);
            self.put(id);
        }
        if self.open.len() < DEEPEST {
            self.open.push((atom("template"), fragment));
        }
    }

    /// The tags that are only there once. More of them only add attributes.
    fn start_page(&mut self, tag: &Tag, name: Atom) {
        if matches!(self.tree.nodes[self.open[0].1].content, Content::Fragment) {
            return;
        }
        let id = if name == atom("html") {
            self.open[0].1
        } else if name == atom("head") {
            if self.body.is_some() {
                return;
            }
            self.need_head();
            return;
        } else {
            self.need_body();
            match self.body {
                Some(body) => body,
                None => return,
            }
        };
        let new = from_tag(&mut self.tree, tag, name, false);
        if let Content::Element(old) = &mut self.tree.nodes[id].content {
            for attribute in new.attributes {
                if old.get_atom(attribute.name).is_none() {
                    old.attributes.push(attribute);
                }
            }
            if old.id == 0 {
                old.id = new.id;
            }
            old.classes.extend(new.classes);
        }
    }

    fn end(&mut self, name: Atom) {
        if name == atom("body") || name == atom("html") {
            return;
        }
        if name == atom("head") {
            if self.body.is_none() {
                self.need_body();
            }
            return;
        }
        if name == atom("form") {
            self.form = None;
        }
        if name == atom("br") || name == atom("p") && self.find(&[name], &WALLS).is_none() {
            // Browsers make these out of ends without a start.
            let id = self.tree.add(element(name));
            self.need_body();
            return self.put(id);
        }
        if HEADINGS.contains(&name) {
            return self.close(&HEADINGS, &WALLS);
        }
        // The end of a cell or a table counts everywhere in it.
        const FAR: [Atom; 10] = [
            atom("table"),
            atom("tr"),
            atom("td"),
            atom("th"),
            atom("tbody"),
            atom("thead"),
            atom("tfoot"),
            atom("caption"),
            atom("template"),
            atom("button"),
        ];
        let walls: &[Atom] = if name == atom("table") || !FAR.contains(&name) && self.drawings > 0 {
            &[]
        } else if FAR.contains(&name) {
            &[atom("table")]
        } else {
            &WALLS
        };
        // These can end after other tags that started in them.
        const LOOSE: [Atom; 12] = [
            atom("a"),
            atom("b"),
            atom("big"),
            atom("code"),
            atom("em"),
            atom("font"),
            atom("i"),
            atom("s"),
            atom("small"),
            atom("strong"),
            atom("tt"),
            atom("u"),
        ];
        let is_strict = self.drawings == 0 && !BLOCKS.contains(&name) && !LOOSE.contains(&name);
        if is_strict && !FAR.contains(&name) && name != atom("li") {
            let walls: Vec<Atom> = WALLS.iter().chain(&BLOCKS).copied().collect();
            return self.close(&[name], &walls);
        }
        self.close(&[name], walls);
    }
}
