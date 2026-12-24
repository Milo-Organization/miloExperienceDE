//! One page that is open, and how far it is scrolled.

use super::address::Address;
use super::form::{self, Input};
use super::forms::Open;
use super::layout::{self, Content as Shown, Layout, Size};
use super::load::{self, Content, Loaded, PictureThread};
use super::page::{Block, Kind, Page, PictureLink};
use super::pictures;
use crate::picture::Picture;
use alloc::string::String;
use alloc::vec::Vec;
use uno::widgets::TextField;

/// How many pictures load at once.
const MOST_AT_ONCE: usize = 4;

pub enum State {
    Waiting,
    Loading(PictureThread),
    Ready(Picture),
    Failed,
}

pub struct Slot {
    pub size: Size,
    pub state: State,
    /// The picture in the size that the page needs, if it has another one.
    pub fitted: Option<Picture>,
}

pub struct View {
    pub address: Address,
    pub page: Page,
    pub layout: Layout,
    pub slots: Vec<Slot>,
    /// Why there is no page.
    pub problem: Option<String>,
    pub scroll: i32,
    /// Where scrolling goes to, bit by bit.
    pub goal: i32,
    /// The places that "back" goes to before it leaves the page.
    pub before: Vec<i32>,
    /// What someone has typed and chosen, for every field.
    pub inputs: Vec<Input>,
    /// The text field that gets the keys.
    pub focus: Option<usize>,
    pub open: Option<Open>,
    /// The width that the layout is for.
    width: i32,
}

impl View {
    pub fn new(loaded: Loaded) -> Self {
        let mut view = Self {
            address: loaded.address,
            page: Page::default(),
            layout: Layout::default(),
            slots: Vec::new(),
            problem: None,
            scroll: 0,
            goal: 0,
            before: Vec::new(),
            inputs: Vec::new(),
            focus: None,
            open: None,
            width: 0,
        };
        match loaded.content {
            Ok(Content::Page(page)) => {
                let new = || Slot {
                    size: Size::Unknown,
                    state: State::Waiting,
                    fitted: None,
                };
                view.slots.resize_with(page.pictures.len(), new);
                view.inputs = page.fields.iter().map(form::start).collect();
                view.page = page;
            }
            Ok(Content::Picture(picture)) => {
                view.page.pictures.push(PictureLink {
                    address: view.address.clone(),
                    text: String::new(),
                    width: 0,
                    height: 0,
                    link: None,
                });
                view.page.blocks.push(Block {
                    kind: Kind::Picture(0),
                    indent: 0,
                    mark: String::new(),
                    spans: Vec::new(),
                    has_gap: false,
                });
                view.slots.push(Slot {
                    size: Size::Known(picture.width as i32, picture.height as i32),
                    state: State::Ready(picture),
                    fitted: None,
                });
            }
            Err(problem) => view.problem = Some(problem),
            // This gets saved, and is never shown.
            Ok(Content::File(_)) => {}
        }
        view
    }

    pub fn title(&self) -> &str {
        match self.page.title.as_str() {
            "" => &self.address.host,
            title => title,
        }
    }

    /// Decides again where everything goes, if the width is another one.
    pub fn fit(&mut self, width: i32) {
        if self.width != width {
            self.width = width;
            self.arrange();
        }
    }

    fn arrange(&mut self) {
        // What is at the top of the window stays there.
        let starts = &self.layout.starts;
        let top = starts.partition_point(|&start| start <= self.scroll);
        let anchor = top.checked_sub(1).filter(|_| self.scroll > 0);
        let old = anchor.map_or(0, |anchor| starts[anchor]);
        self.layout = layout::arrange(&self.page, self.width, |place| self.slots[place].size);
        if let Some(anchor) = anchor {
            let moved = self.layout.starts[anchor] - old;
            self.scroll += moved;
            self.goal += moved;
        }
        for piece in &self.layout.pieces {
            let Shown::Picture(place) = piece.content else {
                continue;
            };
            let slot = &mut self.slots[place];
            let size = (piece.area.width, piece.area.height);
            slot.fitted = match &slot.state {
                State::Ready(picture) if (picture.width as i32, picture.height as i32) != size => {
                    Some(pictures::resize(picture, size.0, size.1))
                }
                _ => None,
            };
        }
    }

    /// The furthest that this can scroll in a window.
    pub fn last(&self, height: i32) -> i32 {
        (self.layout.height - height).max(0)
    }

    /// Goes to the part of the page that the address is about.
    pub fn go_to_part(&mut self, part: &str, height: i32) {
        let found = self.page.parts.iter().find(|(name, _)| name == part);
        let start = match found {
            Some(&(_, block)) => self.layout.starts.get(block).copied(),
            None => (part.is_empty() || part == "top").then_some(0),
        };
        if let Some(start) = start {
            self.goal = (start - 8).clamp(0, self.last(height));
        }
    }

    /// Skips menus that are taller than the window. They are still there above.
    pub fn go_to_main(&mut self, height: i32) {
        let main = self.page.main.and_then(|main| self.layout.starts.get(main));
        if let Some(&start) = main.filter(|&&start| start > height / 2) {
            self.goal = (start - 8).clamp(0, self.last(height));
        }
    }

    /// Starts pictures that will soon be in the window, and takes those that are
    /// done. Returns whether something changed.
    pub fn load_pictures(&mut self, height: i32) -> bool {
        let mut is_changed = false;
        let mut must_arrange = false;
        let mut count = 0;
        for (place, slot) in self.slots.iter_mut().enumerate() {
            match core::mem::replace(&mut slot.state, State::Failed) {
                State::Loading(thread) if thread.is_done() => {
                    is_changed = true;
                    must_arrange = true;
                    slot.size = Size::None;
                    if let Some(picture) = thread.wait() {
                        slot.size = Size::Known(picture.width as i32, picture.height as i32);
                        slot.state = State::Ready(picture);
                    }
                }
                State::Waiting if self.page.pictures.len() <= place => {}
                state => {
                    count += usize::from(matches!(state, State::Loading(_)));
                    slot.state = state;
                }
            }
        }
        if must_arrange {
            self.arrange();
        }
        for piece in &self.layout.pieces {
            let Shown::Picture(place) = piece.content else {
                continue;
            };
            let is_near = piece.area.y < self.scroll + 2 * height
                && piece.area.bottom() > self.scroll - height;
            let slot = &mut self.slots[place];
            if count < MOST_AT_ONCE && is_near && matches!(slot.state, State::Waiting) {
                let address = self.page.pictures[place].address.clone();
                slot.state = match load::picture(address) {
                    Ok(thread) => State::Loading(thread),
                    Err(_) => State::Failed,
                };
                count += 1;
            }
        }
        is_changed
    }

    pub fn is_loading(&self) -> bool {
        let is_loading = |slot: &Slot| matches!(slot.state, State::Loading(_));
        self.slots.iter().any(is_loading)
    }

    /// Gives back the memory of the pictures, while another page is open. They
    /// load again later. Threads that still run are for someone else to end.
    pub fn put_away(&mut self) -> Vec<PictureThread> {
        (self.focus, self.open) = (None, None);
        // Passwords do not stay around.
        for input in &mut self.inputs {
            if let Input::Text(text) = input
                && text.is_secret
            {
                **text = TextField::default();
                text.is_secret = true;
            }
        }
        let mut threads = Vec::new();
        for slot in &mut self.slots {
            slot.fitted = None;
            match core::mem::replace(&mut slot.state, State::Waiting) {
                State::Loading(thread) => threads.push(thread),
                State::Failed => slot.state = State::Failed,
                _ => {}
            }
        }
        threads
    }

    /// The picture at a place on the page.
    pub fn picture_at(&self, x: i32, y: i32) -> Option<usize> {
        let mut pieces = self.layout.pieces.iter();
        pieces.find_map(|piece| match piece.content {
            Shown::Picture(place) if piece.area.contains(x, y) => Some(place),
            _ => None,
        })
    }

    /// The link at a place on the page.
    pub fn link_at(&self, x: i32, y: i32) -> Option<usize> {
        let mut pieces = self.layout.pieces.iter();
        pieces
            .find(|piece| piece.link.is_some() && piece.area.contains(x, y))?
            .link
    }
}
