//! One page that is open, and how far it is scrolled.

use super::choices::Open;
use super::marks::Spot;
use crate::css::cascade::{Cascade, Scopes, Styles};
use crate::css::media::Window;
use crate::css::select::States;
use crate::css::style::Image;
use crate::flow::Flow;
use crate::flow::boxes::{Block, Builder, Pictures};
use crate::pages::address::Address;
use crate::pages::document::{Document, SheetThread};
use crate::pages::form::{Input, Inputs, Kind};
use crate::pages::load::{Content, Loaded, PictureThread};
use crate::pages::tree::{Id, TOP, atom};
use crate::paint::{self, Hold, List, Shape, around_both};
use crate::pictures::Picture;
use crate::pictures::store::Store;
use crate::script::runner::Scripts;
use crate::sound::store::Store as Sounds;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use uno::drawing::Area;

/// If a page takes longer than this to change, it does not follow the mouse.
const SLOW: u64 = 80;
/// How often scripts can ask where things are right after changing them, in
/// milliseconds that all of this takes. After that, they get the old answer.
const PATIENCE: u64 = 2000;
/// How long to wait for more pictures before everything moves, in milliseconds.
const TOGETHER: u64 = 300;

/// A place in the history of one page.
pub struct Place {
    pub address: Address,
    pub scroll: i32,
    pub state: u32,
}

pub struct View {
    pub address: Address,
    pub document: Option<Box<Document>>,
    /// Everything on the page at its place.
    pub list: List,
    pub pictures: Store,
    /// Drawings of the page itself in the sizes that it needs.
    pub drawings: BTreeMap<(Id, i32, i32), Option<Picture>>,
    /// What plays on the page.
    pub sounds: Sounds,
    /// Someone clicked or typed here, so the page may make noise.
    pub has_acted: bool,
    /// Why there is no page.
    pub problem: Option<String>,
    pub scroll: i32,
    /// Where scrolling goes to, bit by bit.
    pub goal: i32,
    /// The places that "back" goes to before it leaves the page, and those that
    /// "forward" goes to.
    pub before: Vec<Place>,
    pub after: Vec<Place>,
    /// What scripts call this place.
    pub state: u32,
    /// How many other pages the history has.
    pub outside: usize,
    /// What someone has typed and chosen, for every field.
    pub inputs: Inputs,
    /// The element that gets the keys.
    pub focus: Option<Id>,
    pub open: Option<Open>,
    /// Where someone started to mark text, and where that ends.
    pub marks: Option<(Spot, Spot)>,
    /// Goes up when someone marks something else.
    pub mark_count: u32,
    /// The color of what is on, and the one on it.
    pub accent: (u32, u32),
    pub styles: Styles,
    pub states: States,
    rules: Scopes,
    /// Sheets that came later, or changed.
    sheets: Vec<SheetThread>,
    /// The version of the tree that the styles are for.
    seen: u64,
    /// How long scripts made us work since they started.
    pub forced: u64,
    /// Elements whose sheets are there now, for scripts.
    pub arrived: Vec<Id>,
    /// The scripts of the page. They are gone while they run.
    pub scripts: Option<Box<Scripts>>,
    /// The page had scripts, but not any more. It has to load again.
    pub is_stale: bool,
    /// Something looks different, even if all is where it was.
    pub is_dirty: bool,
    /// Goes up when things get other places.
    pub changes: u64,
    /// The window that all of this is for.
    pub window: Window,
    must_style: bool,
    pub must_arrange: bool,
    /// When everything got its place, and how long that took.
    arranged: u64,
    cost: u64,
}

struct Known<'a>(&'a Store, &'a Document, &'a Sounds);

impl Pictures for Known<'_> {
    fn size(&self, address: &str) -> Option<(i32, i32)> {
        self.0.size(address)
    }

    fn has_failed(&self, address: &str) -> bool {
        self.0.has_failed(address)
    }

    fn of(&self, id: Id) -> Option<Arc<str>> {
        self.1.images.get(&id).cloned()
    }

    fn film(&self, id: Id) -> Option<(i32, i32)> {
        self.2.players.get(&id)?.film_size()
    }
}

impl View {
    pub fn empty() -> Self {
        let document = Document::empty();
        Self::with(document.base)
    }

    fn with(address: Address) -> Self {
        Self {
            address,
            document: None,
            list: List::default(),
            pictures: Store::default(),
            drawings: BTreeMap::new(),
            sounds: Sounds::default(),
            has_acted: false,
            problem: None,
            scroll: 0,
            goal: 0,
            before: Vec::new(),
            after: Vec::new(),
            state: 0,
            outside: 0,
            inputs: Inputs::default(),
            focus: None,
            open: None,
            marks: None,
            mark_count: 0,
            accent: (0, 0),
            styles: Styles::default(),
            states: States::default(),
            rules: Scopes::default(),
            sheets: Vec::new(),
            seen: 0,
            forced: 0,
            arrived: Vec::new(),
            scripts: None,
            is_stale: false,
            is_dirty: false,
            changes: 0,
            window: Window {
                width: 0,
                height: 0,
                is_dark: false,
            },
            must_style: false,
            must_arrange: false,
            arranged: 0,
            cost: 0,
        }
    }

    pub fn new(loaded: Loaded) -> Self {
        let mut view = Self::with(loaded.address);
        match loaded.content {
            Ok(Content::Page(document)) => {
                let wants_keys = |id: &Id| {
                    let element = document.tree.element(*id);
                    element.is_some_and(|element| element.has("autofocus"))
                };
                let mut fields = document.fields.iter().filter(|field| !field.is_off);
                view.focus = fields
                    .find(|field| wants_keys(&field.node))
                    .map(|field| field.node);
                view.document = Some(document);
            }
            Ok(Content::Picture(document, picture)) => {
                let address = document.images.values().next().cloned();
                view.pictures
                    .put(address.unwrap_or_else(|| "".into()), picture);
                view.document = Some(document);
            }
            Ok(Content::Sound(document)) => {
                // Whoever opens this wants to hear it.
                let tree = &document.tree;
                view.sounds.chosen = tree.find("audio").or_else(|| tree.find("video"));
                view.document = Some(document);
                view.has_acted = true;
            }
            Err(problem) => view.problem = Some(problem),
            // This gets saved, and is never shown.
            Ok(Content::File(_)) => {}
        }
        view
    }

    pub fn title(&self) -> &str {
        match &self.document {
            Some(document) if !document.title.is_empty() => &document.title,
            _ => &self.address.host,
        }
    }

    /// Gives everything a new place, if the window or something else has changed.
    pub fn fit(&mut self, width: i32, height: i32, is_dark: bool) {
        let window = Window {
            width,
            height,
            is_dark,
        };
        if self.window != window {
            self.window = window;
            if let Some(document) = &self.document {
                self.rules = document.rules(&window);
            }
            self.must_style = true;
        }
        self.notice();
        if self.must_style || self.must_arrange {
            self.arrange();
        }
    }

    /// Where the page is now.
    pub fn place(&self) -> Place {
        Place {
            address: self.address.clone(),
            scroll: self.scroll,
            state: self.state,
        }
    }

    /// Goes to a place in the history of this page. Returns whether there is one.
    pub fn go_along(&mut self, steps: i32) -> bool {
        if steps == 0 {
            return true;
        }
        let from = if steps < 0 { &self.before } else { &self.after };
        if from.len() < steps.unsigned_abs() as usize {
            return false;
        }
        let before = self.address.to_string();
        for _ in 0..steps.unsigned_abs() {
            let now = self.place();
            let next = if steps < 0 {
                self.after.push(now);
                self.before.pop()
            } else {
                self.before.push(now);
                self.after.pop()
            };
            if let Some(next) = next {
                self.goal = next.scroll;
                self.state = next.state;
                self.address = next.address;
            }
        }
        self.go_on_at(self.address.clone());
        self.tell_moved(before);
        true
    }

    /// The same page has another address now.
    pub fn go_on_at(&mut self, address: Address) {
        if let Some(document) = &mut self.document {
            document.move_to(&address);
        }
        self.address = address;
    }

    /// The window that the page is for.
    pub fn window(&self) -> Window {
        self.window
    }

    /// Follows the changes that scripts made.
    pub fn notice(&mut self) {
        let Some(document) = &mut self.document else {
            return;
        };
        if document.tree.version == self.seen {
            return;
        }
        if document.refresh(&mut self.sheets) {
            self.rules = document.rules(&self.window);
        }
        self.seen = document.tree.version;
        self.must_style = true;
        if self.focus.is_some_and(|node| !document.tree.is_shown(node)) {
            self.focus = None;
        }
        if self
            .open
            .is_some_and(|open| document.field(open.field).is_none())
        {
            self.open = None;
        }
    }

    /// Makes sure that everything is where it belongs, because a script wants to know.
    pub fn update(&mut self) {
        if self.window.width == 0 || self.forced > PATIENCE {
            return;
        }
        self.notice();
        if self.must_style || self.must_arrange {
            self.arrange();
            self.forced += self.cost + 1;
        }
    }

    /// Something needs another look, and it is time for that. Pages that change all the
    /// time get slower ones.
    pub fn wants_look(&self) -> bool {
        self.is_old() && uno::uptime() - self.arranged >= (3 * self.cost).min(2000)
    }

    /// Do people still see how the page was before?
    pub fn is_old(&self) -> bool {
        let version = self
            .document
            .as_ref()
            .map_or(0, |document| document.tree.version);
        version != self.seen || self.must_style
    }

    /// Takes sheets that are there now.
    fn take_sheets(&mut self) {
        let Some(document) = &mut self.document else {
            return;
        };
        let mut place = 0;
        while place < self.sheets.len() {
            if !self.sheets[place].is_done() {
                place += 1;
                continue;
            }
            let done = self.sheets.remove(place);
            self.arrived.push(done.node);
            if document.take_sheets(done) {
                self.rules = document.rules(&self.window);
                self.must_style = true;
            }
        }
    }

    /// Where an element is on the page, and whether it moves with it.
    pub fn area_of_node(&self, id: Id) -> Option<(Area, Hold)> {
        self.area_in(id, 0)
    }

    fn area_in(&self, id: Id, depth: usize) -> Option<(Area, Hold)> {
        if let Some(&area) = self.list.areas.get(&id) {
            return Some(area);
        }
        // Something in a line only has what is in it.
        let tree = &self.document.as_ref()?.tree;
        if depth > 20 || tree.element(id).is_none() || self.styles.get(id).is_none() {
            return None;
        }
        let areas = tree.shown(id).filter_map(|id| self.area_in(id, depth + 1));
        areas.reduce(|(one, hold), (two, _)| (around_both(one, two), hold))
    }

    /// Gives the keys to an element, or to none.
    pub fn focus_node(&mut self, node: Option<Id>) {
        self.focus = node;
        self.update_states();
    }

    fn arrange(&mut self) {
        let start = uno::uptime();
        let Some(document) = &self.document else {
            return;
        };
        let tree = &document.tree;
        if core::mem::take(&mut self.must_style) {
            let cascade = Cascade::new(tree, &self.rules, &self.states, self.window);
            self.styles = cascade.run();
            self.drawings.clear();
        }
        self.must_arrange = false;
        // What is at the top of the window stays there.
        let is_text = |item: &&paint::Item| matches!(item.shape, Shape::Text { .. });
        let top = |list: &List, scroll: i32| {
            let mut texts = list.items.iter().filter(is_text);
            let item = texts.find(|item| item.hold == Hold::None && item.area.y >= scroll)?;
            Some((item.node?, item.area.y))
        };
        let anchor = top(&self.list, self.scroll).filter(|_| self.scroll > 0);
        let marked = self.anchored();
        let known = Known(&self.pictures, document, &self.sounds);
        let mut builder = Builder {
            tree,
            styles: &self.styles,
            pictures: &known,
            blocks: Vec::new(),
            texts: 0,
        };
        let root = builder.page();
        let blocks: Vec<Block> = builder.blocks;
        let window = (self.window.width, self.window.height);
        self.list = match root {
            Some(root) => {
                let page = Flow::new(&blocks, tree, &known, window).page(root);
                paint::list(&page, &blocks, tree)
            }
            None => List::default(),
        };
        self.marks = marked.and_then(|[from, to]| self.spot_in(from).zip(self.spot_in(to)));
        if let Some((node, old)) = anchor {
            let mut texts = self.list.items.iter().filter(is_text);
            if let Some(item) = texts.find(|item| item.node == Some(node)) {
                self.scroll += item.area.y - old;
                self.goal += item.area.y - old;
            }
        }
        let last = self.last(self.window.height);
        self.scroll = self.scroll.clamp(0, last);
        self.goal = self.goal.clamp(0, last);
        self.arranged = uno::uptime();
        self.cost = self.arranged - start;
        self.changes += 1;
    }

    /// The furthest that this can scroll in a window.
    pub fn last(&self, height: i32) -> i32 {
        (self.list.height - height).max(0)
    }

    /// Goes to the part of the page that the address is about.
    pub fn go_to_part(&mut self, part: &str, height: i32) {
        let Some(document) = &self.document else {
            return;
        };
        let part = crate::pages::load::decoded(part);
        let name = atom(&part);
        let mut nodes = document.tree.inside(TOP);
        let found = nodes.find(|&id| {
            let element = document.tree.element(id);
            element.is_some_and(|element| {
                element.id == name || element.is("a") && element.get("name") == Some(&part)
            })
        });
        let start = match found {
            Some(node) => {
                // Something empty is where the next thing is.
                let items = self
                    .list
                    .items
                    .iter()
                    .filter(|item| item.hold != Hold::Window);
                let places = items.filter_map(|item| Some((item.node?, item.area.y)));
                let places: BTreeMap<Id, i32> = places.collect();
                let tree = &document.tree;
                let mut after = tree.inside(TOP).skip_while(|&id| id != node);
                after.find_map(|id| places.get(&id).copied())
            }
            None => (part.is_empty() || part == "top").then_some(0),
        };
        if let Some(start) = start {
            self.goal = (start - 8).clamp(0, self.last(height));
        }
    }

    /// Starts pictures that will soon be in the window, and takes those that are
    /// done. Returns whether something changed.
    pub fn load_pictures(&mut self, height: i32) -> bool {
        let mut is_changed = self.pictures.take();
        self.must_arrange |= is_changed;
        if !self.sheets.is_empty() {
            self.take_sheets();
            is_changed |= self.must_style;
        }
        let Some(document) = &self.document else {
            return false;
        };
        let near = self.scroll - height..self.scroll + 2 * height;
        let page = &self.address;
        let want = |store: &mut Store, address: &Arc<str>| store.want(address, page);
        for item in &self.list.items {
            let is_near = item.hold != Hold::None
                || (item.area.y < near.end && item.area.bottom() >= near.start);
            if !is_near || item.alpha == 0 {
                continue;
            }
            if let Shape::Picture(address) = &item.shape {
                want(&mut self.pictures, address);
            }
            if let Shape::Film(node) = &item.shape
                && let Some(address) = document.images.get(node)
            {
                want(&mut self.pictures, address);
            }
            if matches!(item.shape, Shape::Box(..)) {
                let backs = item
                    .style
                    .backs
                    .iter()
                    .filter_map(|back| back.image.as_ref());
                for image in backs.chain(&item.style.mask) {
                    if let Image::Address(address) = image {
                        want(&mut self.pictures, &document.whole(address));
                    }
                }
            }
        }
        if let Some(page) = &self.list.page {
            for back in &page.backs {
                if let Some(Image::Address(address)) = &back.image {
                    want(&mut self.pictures, &document.whole(address));
                }
            }
        }
        if self.must_arrange {
            let passed = uno::uptime() - self.arranged;
            if !self.pictures.is_loading() || passed > TOGETHER.max(4 * self.cost) {
                self.arrange();
                is_changed = true;
            }
        }
        is_changed
    }

    pub fn waits_for_sheets(&self) -> bool {
        !self.sheets.is_empty()
    }

    pub fn is_loading(&self) -> bool {
        self.pictures.is_loading() || self.must_arrange || !self.sheets.is_empty()
    }

    /// Gives back the memory of the pictures. They load again later. Threads that
    /// still run are for someone else to end.
    pub fn drop_pictures(&mut self) -> Vec<PictureThread> {
        self.drawings.clear();
        self.pictures.put_away()
    }

    /// Gives back what a page does not need while another one is open.
    pub fn put_away(&mut self) -> Vec<PictureThread> {
        (self.focus, self.open) = (None, None);
        // Passwords do not stay around.
        for input in self.inputs.0.values_mut() {
            if let Input::Text(typed) = input
                && typed.is_secret
            {
                typed.clear();
            }
        }
        self.drop_pictures()
    }

    /// The element at a place on the page that is in the window.
    fn node_at(&self, x: i32, y: i32) -> Option<Id> {
        self.list.node_at(x, y, self.scroll)
    }

    /// Everything around a place, from the inside.
    pub fn around(&self, x: i32, y: i32) -> Vec<Id> {
        let node = self.node_at(x, y).zip(self.document.as_ref());
        node.map(|(node, document)| document.tree.around_shown(node).collect())
            .unwrap_or_default()
    }

    /// The address of the picture at a place on the page.
    pub fn picture_at(&self, x: i32, y: i32) -> Option<Address> {
        let node = self.node_at(x, y)?;
        let address = self.document.as_ref()?.images.get(&node)?;
        Address::parse(address)
    }

    pub fn link(&self, node: Id) -> Option<Address> {
        self.document.as_ref()?.link(node)
    }

    /// Does a link want a tab of its own?
    pub fn wants_tab(&self, node: Id) -> bool {
        let element = self.document.as_ref().and_then(|d| d.tree.element(node));
        element.is_some_and(|element| element.get("target") == Some("_blank"))
    }

    /// What a click at a place on the page is for.
    pub fn target_at(&self, x: i32, y: i32) -> Option<crate::Target> {
        use crate::Target;
        let document = self.document.as_ref()?;
        let tree = &document.tree;
        for id in self.around(x, y) {
            let Some(element) = tree.element(id) else {
                continue;
            };
            if document.link(id).is_some() {
                return Some(Target::Link(id));
            }
            let is_field = |&node: &Id| {
                let field = document.field(node);
                field.is_some_and(|field| !field.is_off && field.kind != Kind::Hidden)
            };
            if is_field(&id) {
                return Some(Target::Input(id));
            }
            if element.is("audio") || element.is("video") && element.has("controls") {
                return Some(Target::Sound(id));
            }
            if element.is("label") {
                let named = element.get("for").map(atom);
                let node = match named {
                    Some(name) => tree
                        .inside(TOP)
                        .find(|&node| tree.element(node).is_some_and(|e| e.id == name)),
                    None => tree.inside(id).find(is_field),
                };
                if let Some(node) = node.filter(is_field) {
                    return Some(Target::Input(node));
                }
            }
            if element.is("summary")
                && let Some(parent) = tree.nodes[id].parent
                && tree.is(parent, "details")
            {
                return Some(Target::Fold(parent));
            }
        }
        None
    }

    /// Opens or closes a part of the page.
    pub fn fold(&mut self, node: Id) {
        if let Some(document) = &mut self.document {
            document.tree.turn(node, "open");
            self.must_style = true;
        }
    }

    /// Tells the page what the mouse is over. Returns whether it may look different.
    pub fn hover(&mut self, place: Option<(i32, i32)>, is_pressed: bool) -> bool {
        let hovered = place.map_or(Vec::new(), |(x, y)| self.around(x, y));
        if (hovered == self.states.hovered && is_pressed == self.states.is_pressed)
            || self.cost > SLOW
        {
            return false;
        }
        let old = core::mem::replace(&mut self.states.hovered, hovered);
        let was_pressed = core::mem::replace(&mut self.states.is_pressed, is_pressed);
        let watched = self.states.watched.borrow();
        let new = &self.states.hovered;
        let mut different = old.iter().filter(|id| !new.contains(id)).chain(
            new.iter()
                .filter(|id| !old.contains(id) || was_pressed != is_pressed),
        );
        let matters = different.any(|id| watched.contains(id));
        self.must_style |= matters;
        matters
    }

    /// Looks for rules about fields after someone did something with them.
    pub fn update_states(&mut self) {
        let Some(document) = &self.document else {
            return;
        };
        let fields = &document.fields;
        self.states.focused = self.focus;
        self.states.changed = fields
            .iter()
            .filter(|field| {
                let input = self.inputs.0.get(&field.node);
                matches!(input, Some(Input::On(is_on)) if *is_on != field.is_on)
            })
            .map(|field| field.node)
            .collect();
        let watched = self.states.watched.borrow();
        self.must_style |= fields.iter().any(|field| watched.contains(&field.node));
    }
}
