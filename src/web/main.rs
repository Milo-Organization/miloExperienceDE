//! A web browser: pages with their styles, pictures, forms and scripts.
//!
//!   run web https://example.com

#![no_std]
#![no_main]
// "to_number" and others can call functions of a page, and those change things. Whole
// pages move from the thread that reads them, so nobody shares their sheets.
#![allow(clippy::wrong_self_convention, clippy::arc_with_non_send_sync)]

extern crate alloc;

mod css;
mod flow;
mod pages;
mod paint;
#[path = "../shared/picture/mod.rs"]
mod picture;
mod pictures;
mod script;
mod sound;
mod video;
mod window;

use crate::pages::address::{self, Address};
use crate::pages::cookies;
use crate::pages::downloads::{Download, SaveThread};
use crate::script::page::SharedStorage;
use crate::script::runner::Library;
use crate::window::asking::Asking;
use crate::window::events::Mouse;
use crate::window::marking::Marking;
use crate::window::popup::Popup;
use crate::window::strip::{self, Group};
use crate::window::tab::{Rest, Room, Tab};
use crate::window::tabs::Drag;
use crate::window::view::View;
use crate::window::{draw, shelf};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::screen::KeyEvent;
use uno::threads::Thread;
use uno::widgets::{Hover, Ui};
use uno::windows::{Event, Window};
use uno::{Error, Program};

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

/// How long a frame lasts while something moves.
const FRAME: u64 = 16;
/// How often to look whether something is there.
const LOAD: u64 = 40;
const IDLE: u64 = 1000;
/// How far one line of the wheel goes.
const LINE: i32 = 32;
/// Finds pages for words.
const SEARCH: &str = "https://lite.duckduckgo.com/lite/?q=";
const NAME: &str = " - Web";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Back,
    Forward,
    Reload,
    Field,
    /// The start of the address, with the lock.
    Site,
    ScrollBar,
    /// The element of a link on the page.
    Link(usize),
    /// The element of a field on the page.
    Input(usize),
    /// A place in the list that is open.
    Choice(usize),
    /// An element that can be open or closed.
    Fold(usize),
    /// The controls of something that plays.
    Sound(usize),
    /// The numbers of tabs and groups.
    Tab(u32),
    CloseTab(u32),
    Group(u32),
    NewTab,
    /// One of the colors that a group can have.
    Color(usize),
    /// A place in the menu of the right button.
    Entry(usize),
    /// These two are places in `Browser::downloads`.
    Stop(usize),
    Folder(usize),
}

struct Browser {
    window: Window,
    ui: Ui,
    /// There is always one, and this many of them are to its left.
    tabs: Vec<Tab>,
    now: usize,
    groups: Vec<Group>,
    /// Tabs that can come back, and where they were.
    closed: Vec<(usize, Tab)>,
    next_id: u32,
    drag: Option<Drag>,
    hover: Hover<Target>,
    /// The buttons of the mouse before.
    buttons: u8,
    pointer: (i32, i32),
    rest: Rest,
    programs: Vec<Program>,
    downloads: Vec<Download>,
    old_downloads: Vec<SaveThread>,
    popup: Option<Popup>,
    /// A question that comes before everything else.
    asking: Option<Asking>,
    /// What the engine for scripts starts with, and what pages keep for later.
    library: Library,
    storage: SharedStorage,
    mouse: Mouse,
    marking: Marking,
    /// Keys that pages may still want to have an effect.
    keys: VecDeque<(u32, KeyEvent)>,
    next_key: u32,
    /// The keys that are held, and the one that got pressed last.
    held: u8,
    last_key: Option<u16>,
    /// What the title of the window is about.
    title: String,
    is_done: bool,
    is_dirty: bool,
    /// Places on the page with films that have a new picture.
    films: Vec<Area>,
}

fn main(argument: &str) {
    if let Err(error) = run(argument) {
        uno::println!("this did not work: {error}");
        uno::exit(1);
    }
}

fn run(argument: &str) -> Result<(), Error> {
    let mut browser = Browser {
        window: Window::new("Web", 960, 640)?,
        ui: Ui::default(),
        tabs: Vec::from([Tab::new(0, None)]),
        now: 0,
        groups: Vec::new(),
        closed: Vec::new(),
        next_id: 0,
        drag: None,
        hover: Hover::default(),
        buttons: 0,
        pointer: (0, 0),
        rest: Rest::default(),
        programs: Vec::new(),
        downloads: Vec::new(),
        old_downloads: Vec::new(),
        popup: None,
        asking: None,
        library: Library::new(),
        storage: SharedStorage::default(),
        mouse: Mouse::default(),
        marking: Marking::default(),
        keys: VecDeque::new(),
        next_key: 1,
        held: 0,
        last_key: None,
        title: String::new(),
        is_done: false,
        is_dirty: true,
        films: Vec::new(),
    };
    cookies::load();
    if !argument.trim().is_empty() {
        browser.go_to_text(argument);
    }
    // What gets drawn goes here first, so that the window never shows half of it.
    let mut back = Vec::new();
    let mut last = uno::uptime();
    let mut moves = false;
    while !browser.is_done {
        browser.take_pages();
        browser.load_pictures();
        browser.look_at_downloads();
        browser.run_sounds();
        browser.run_scripts()?;
        browser.pull();
        browser.scroll_on()?;
        if browser.is_dirty {
            browser.draw(&mut back)?;
        } else {
            browser.draw_films(&mut back)?;
        }
        let view = browser.tabs[browser.now].view.as_ref();
        let wait = match () {
            () if moves => FRAME,
            () if view.is_some_and(|view| view.goal != view.scroll) => FRAME,
            () if browser.tabs.iter().any(|tab| tab.loading.is_some()) => LOAD,
            () if browser.downloads.iter().any(Download::is_running) => LOAD,
            () if view.is_some_and(View::is_loading) => LOAD,
            () if view.is_some_and(View::is_old) => LOAD,
            () => IDLE,
        };
        let wait = wait.min(browser.script_rest()).min(browser.sound_rest());
        let mut next = browser.window.next_event(wait);
        // Drawing once for many events is enough.
        loop {
            match next {
                Ok(Event::Close) => browser.is_done |= browser.may_close(),
                Ok(event) => browser.react(event)?,
                Err(Error::TimedOut) => break,
                Err(error) => return Err(error),
            }
            next = browser.window.next_event(0);
        }
        browser.end_old();
        cookies::save(false);
        browser.storage.borrow_mut().save(false);
        let now = uno::uptime();
        let passed = if moves { now - last } else { FRAME };
        last = now;
        let asking = browser.asking.as_mut();
        let still = asking.is_some_and(|asking| asking.dialog.step(passed.min(100) as u32));
        browser.is_dirty |= still || moves;
        moves = still;
    }
    browser.downloads.iter().for_each(Download::give_up);
    cookies::save(true);
    browser.storage.borrow_mut().save(true);
    Ok(())
}

fn end_threads<T>(threads: &mut Vec<Thread<T>>) {
    let mut place = 0;
    while place < threads.len() {
        if threads[place].is_done() {
            threads.swap_remove(place).wait();
        } else {
            place += 1;
        }
    }
}

/// What someone means with what they typed.
fn meant(text: &str) -> Option<Address> {
    let text = text.trim();
    // Addresses can have others in them, so the kind has to be at the start.
    let has_kind = text
        .split_once("://")
        .is_some_and(|(kind, _)| kind.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    if has_kind {
        return Address::parse(text);
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let name = host.split(':').next().unwrap_or("");
    let is_number = name.split('.').all(|part| part.parse::<u8>().is_ok());
    let is_host = !text.contains(' ') && (name.contains('.') || name == "localhost");
    if is_host && !name.ends_with('.') {
        // Devices at home rarely have a certificate.
        let is_near = name == "localhost" || is_number;
        let kind = if is_near { "http" } else { "https" };
        if let Some(address) = Address::parse(&format!("{kind}://{text}")) {
            return Some(address);
        }
    }
    search(text)
}

/// The address that finds pages for words.
fn search(text: &str) -> Option<Address> {
    let words = address::encode(text, "&+#%?=/").replace("%20", "+");
    (!text.is_empty()).then(|| Address::parse(&format!("{SEARCH}{words}")))?
}

impl Browser {
    /// The window without the downloads at the bottom.
    fn room(&self) -> Area {
        let mut area = self.window.area();
        area.height = (area.height - shelf::height(&self.downloads)).max(0);
        area
    }

    fn page_height(&self) -> i32 {
        draw::page_area(self.room()).height
    }

    fn page_room(&self) -> Room {
        Room {
            width: self.window.width(),
            height: self.page_height(),
            is_dark: self.ui.look.is_dark,
        }
    }

    fn go_to_text(&mut self, text: &str) {
        match meant(text) {
            Some(address) => self.go_to(address, false),
            None if text.trim().is_empty() => {}
            None => {
                let problem = format!("\"{}\" is not an address that this can open", text.trim());
                // There is no address to show, so this one stands for it.
                if let Some(address) = Address::parse("http://unknown/") {
                    let tab = &mut self.tabs[self.now];
                    tab.stop_loading(&mut self.rest);
                    tab.fail(address, problem, &mut self.rest);
                    self.show_title();
                }
            }
        }
    }

    /// Goes where someone wants to go, without a page that has a link to it.
    fn go_to(&mut self, address: Address, is_again: bool) {
        let height = self.page_height();
        self.tabs[self.now].go_to(address, None, is_again, height, &mut self.rest);
        self.is_dirty = true;
    }

    /// The address of the page that is open.
    fn page_address(&self) -> Option<Address> {
        let view = self.tabs[self.now].view.as_ref();
        view.map(|view| view.address.clone())
    }

    /// Follows a link on the page that is open.
    fn follow(&mut self, address: Address, wants_tab: bool) {
        let (from, height) = (self.page_address(), self.page_height());
        if wants_tab {
            self.open_in_tab(address, from, true);
        } else {
            self.tabs[self.now].go_to(address, from, false, height, &mut self.rest);
        }
        self.is_dirty = true;
    }

    fn stop_loading(&mut self) {
        self.is_dirty |= self.tabs[self.now].stop_loading(&mut self.rest);
    }

    /// Gets pictures for the page that is open.
    fn load_pictures(&mut self) {
        let height = self.page_height();
        if let Some(view) = &mut self.tabs[self.now].view {
            self.is_dirty |= view.load_pictures(height);
        }
    }

    /// Something else is open now.
    fn show_title(&mut self) {
        self.close_popup();
        self.hover.clear();
        self.is_dirty = true;
        self.write_title();
    }

    fn write_title(&mut self) {
        self.title = self.tabs[self.now].title().into();
        let title = &self.title;
        // The end has to fit, because the desktop knows this app by it. A page
        // could call itself "Settings" otherwise.
        let most = uno::windows::TITLE_SIZE - NAME.len();
        let title: String = title.chars().filter(|c| !c.is_control()).collect();
        let short = &title[..title.floor_char_boundary(most)];
        let _ = self.window.set_title(&format!("{short}{NAME}"));
    }

    fn go_back(&mut self) {
        self.tabs[self.now].go_back(&mut self.rest);
        self.show_title();
    }

    fn go_forward(&mut self) {
        self.tabs[self.now].go_forward(&mut self.rest);
        self.show_title();
    }

    fn reload(&mut self) {
        let tab = &self.tabs[self.now];
        if tab.loading.is_some() {
            self.stop_loading();
        } else if let Some(view) = &tab.view {
            self.go_to(view.address.clone(), true);
        }
    }

    /// Gives back what threads and programs needed that have ended.
    fn end_old(&mut self) {
        end_threads(&mut self.old_downloads);
        end_threads(&mut self.rest.pages);
        end_threads(&mut self.rest.pictures);
        end_threads(&mut self.rest.scripts);
        end_threads(&mut self.rest.sounds);
        let mut place = 0;
        while place < self.programs.len() {
            if uno::screen::Wait::any(&[self.programs[place].ended()], 0).is_ok() {
                let _ = self.programs.swap_remove(place).wait();
            } else {
                place += 1;
            }
        }
    }

    fn scroll_by(&mut self, distance: i32) {
        let height = self.page_height();
        if let Some(view) = &mut self.tabs[self.now].view {
            let goal = view.goal.saturating_add(distance);
            view.goal = goal.clamp(0, view.last(height));
        }
    }

    /// Moves a part of the way to where scrolling goes.
    fn scroll_on(&mut self) -> Result<(), Error> {
        let height = self.page_height();
        let Some(view) = &mut self.tabs[self.now].view else {
            return Ok(());
        };
        view.goal = view.goal.clamp(0, view.last(height));
        if view.scroll == view.goal {
            return Ok(());
        }
        let rest = view.goal - view.scroll;
        let step = rest / 3;
        view.scroll += if step == 0 { rest.signum() } else { step };
        self.is_dirty = true;
        let (x, y) = self.pointer;
        self.point(x, y, self.buttons)
    }

    fn draw(&mut self, back: &mut Vec<u32>) -> Result<(), Error> {
        let (width, height) = (self.window.width() as u32, self.window.height() as u32);
        let count = width as usize * height as usize;
        if back.len() != count {
            *back = vec![0; count];
        }
        let page_height = self.page_height();
        if let Some(view) = &mut self.tabs[self.now].view {
            view.fit(width as i32, page_height, self.ui.look.is_dark);
        }
        // The page ends where the downloads start.
        let room = self.room().height as u32;
        let size = (width as i32, room as i32);
        let tab = &mut self.tabs[self.now];
        draw::draw(back, size, &self.ui, tab, &self.hover);
        let mut canvas = Canvas::new(&mut back[..(width * room) as usize], width, room);
        let now = self.tabs[self.now].id;
        let (tabs, groups) = (&self.tabs, &self.groups);
        strip::draw(&mut canvas, &self.ui, tabs, groups, now, &self.hover);
        if let Some(popup) = &self.popup {
            popup.draw(&mut canvas, &self.ui, &self.groups, &self.hover);
        }
        let area = self.window.area();
        let mut canvas = Canvas::new(back, width, height);
        shelf::draw(&mut canvas, &self.ui, &self.downloads, &self.hover);
        if let Some(asking) = &self.asking {
            let question = asking.about.question(&asking.title, &asking.text);
            asking.dialog.draw(&mut canvas, &self.ui, area, &question);
        }
        self.window.canvas().copy(area, back, width as usize);
        self.is_dirty = false;
        self.window.show_all()
    }
}
