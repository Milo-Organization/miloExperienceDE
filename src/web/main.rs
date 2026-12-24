//! A small web browser: pages as text with links and pictures. It leaves out the
//! programs that pages bring along, and the way that they want to look.
//!
//!   run web https://example.com

#![no_std]
#![no_main]

extern crate alloc;

mod address;
mod build;
mod downloads;
mod draw;
mod fetch;
mod fields;
mod form;
mod forms;
mod html;
mod input;
mod layout;
mod load;
mod menus;
mod names;
mod page;
#[path = "../picture/mod.rs"]
mod picture;
mod pictures;
mod popup;
mod shelf;
mod view;
mod webp;

use address::Address;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use downloads::{Download, SaveThread, Source};
use load::{Content, Loaded, PageThread, PictureThread};
use popup::Popup;
use uno::drawing::{Area, Canvas};
use uno::threads::Thread;
use uno::widgets::{Dialog, Hover, TextField, Ui};
use uno::windows::{Event, Window};
use uno::{Error, Program};
use view::View;

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

/// How long a frame lasts while something moves.
const FRAME: u64 = 16;
/// How often to look whether something is there.
const LOAD: u64 = 40;
const IDLE: u64 = 1000;
/// How many pages "back" can return to.
const HISTORY: usize = 20;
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
    ScrollBar,
    /// A place in `Page::links`.
    Link(usize),
    /// A place in `Page::fields`.
    Input(usize),
    /// A place in the list that is open.
    Choice(usize),
    /// A place in the menu of the right button.
    Entry(usize),
    /// These two are places in `Browser::downloads`.
    Stop(usize),
    Folder(usize),
}

struct Loading {
    address: Address,
    thread: PageThread,
    since: u64,
    /// The same page once more, which stays where it is.
    is_again: bool,
}

struct Browser {
    window: Window,
    ui: Ui,
    field: TextField,
    is_typing: bool,
    is_all_chosen: bool,
    hover: Hover<Target>,
    /// The buttons of the mouse before.
    buttons: u8,
    pointer: (i32, i32),
    view: Option<View>,
    back: Vec<View>,
    forward: Vec<View>,
    loading: Option<Loading>,
    /// Nobody waits for these any more, but they have to end.
    old_pages: Vec<PageThread>,
    old_pictures: Vec<PictureThread>,
    programs: Vec<Program>,
    downloads: Vec<Download>,
    old_downloads: Vec<SaveThread>,
    popup: Option<Popup>,
    /// Whether to stop the downloads and close.
    asking: Option<Dialog>,
    is_done: bool,
    is_dirty: bool,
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
        field: TextField::default(),
        is_typing: true,
        is_all_chosen: false,
        hover: Hover::default(),
        buttons: 0,
        pointer: (0, 0),
        view: None,
        back: Vec::new(),
        forward: Vec::new(),
        loading: None,
        old_pages: Vec::new(),
        old_pictures: Vec::new(),
        programs: Vec::new(),
        downloads: Vec::new(),
        old_downloads: Vec::new(),
        popup: None,
        asking: None,
        is_done: false,
        is_dirty: true,
    };
    if !argument.trim().is_empty() {
        browser.go_to_text(argument);
    }
    // What gets drawn goes here first, so that the window never shows half of it.
    let mut back = Vec::new();
    let mut last = uno::uptime();
    let mut moves = false;
    while !browser.is_done {
        browser.take_page();
        browser.look_at_downloads();
        browser.scroll_on()?;
        if browser.is_dirty {
            browser.draw(&mut back)?;
        }
        let view = browser.view.as_ref();
        let wait = match () {
            () if moves => FRAME,
            () if view.is_some_and(|view| view.goal != view.scroll) => FRAME,
            () if browser.loading.is_some() => LOAD,
            () if browser.downloads.iter().any(Download::is_running) => LOAD,
            () if view.is_some_and(View::is_loading) => LOAD,
            () => IDLE,
        };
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
        let now = uno::uptime();
        let passed = if moves { now - last } else { FRAME };
        last = now;
        let dialog = browser.asking.as_mut();
        let still = dialog.is_some_and(|dialog| dialog.step(passed.min(100) as u32));
        browser.is_dirty |= still || moves;
        moves = still;
    }
    browser.downloads.iter().for_each(Download::give_up);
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
    if text.contains("://") {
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

    fn go_to_text(&mut self, text: &str) {
        match meant(text) {
            Some(address) => self.go_to(address, false),
            None if text.trim().is_empty() => {}
            None => {
                let problem = format!("\"{}\" is not an address that this can open", text.trim());
                // There is no address to show, so this one stands for it.
                if let Some(address) = Address::parse("http://unknown/") {
                    self.stop_loading();
                    self.show(View::new(Loaded {
                        address,
                        content: Err(problem),
                    }));
                }
            }
        }
    }

    fn go_to(&mut self, address: Address, is_again: bool) {
        self.stop_loading();
        self.is_typing = false;
        self.is_dirty = true;
        let height = self.page_height();
        if let Some(view) = &mut self.view
            && !is_again
            && !address.part.is_empty()
            && view.address.is_same_page(&address)
        {
            view.before.push(view.scroll);
            view.go_to_part(&address.part, height);
            view.address = address;
            return;
        }
        self.load(address, None, is_again);
    }

    /// Asks a server for a page. `answer` is what a form sends to it.
    fn load(&mut self, address: Address, answer: Option<String>, is_again: bool) {
        self.stop_loading();
        self.is_dirty = true;
        match load::page(address.clone(), answer) {
            Ok(thread) => {
                self.loading = Some(Loading {
                    address,
                    thread,
                    since: uno::uptime(),
                    is_again,
                });
            }
            Err(error) => self.show(View::new(Loaded {
                address,
                content: Err(error.to_string()),
            })),
        }
    }

    fn stop_loading(&mut self) {
        if let Some(loading) = self.loading.take() {
            self.old_pages.push(loading.thread);
            self.is_dirty = true;
        }
    }

    /// Shows a page that is there now, and pictures.
    fn take_page(&mut self) {
        if let Some(loading) = self.loading.take_if(|loading| loading.thread.is_done()) {
            let part = loading.address.part;
            let loaded = match loading.thread.wait() {
                // The page before stays open.
                Loaded {
                    content: Ok(Content::File(answer)),
                    ..
                } => return self.save(Source::Answer(answer)),
                loaded => loaded,
            };
            let mut view = View::new(loaded);
            view.fit(self.window.width());
            let height = self.page_height();
            if loading.is_again
                && let Some(old) = self.view.take()
            {
                view.scroll = old.scroll.clamp(0, view.last(height));
                view.goal = view.scroll;
                self.put_away(old);
                self.view = Some(view);
                self.show_title();
            } else {
                if part.is_empty() {
                    view.go_to_main(height);
                } else {
                    view.go_to_part(&part, height);
                }
                view.scroll = view.goal;
                self.show(view);
            }
            self.is_dirty = true;
        }
        let height = self.page_height();
        if let Some(view) = &mut self.view {
            self.is_dirty |= view.load_pictures(height);
        }
        self.is_dirty |= self.loading.is_some();
    }

    /// Opens a new page. "Back" returns to the one before.
    fn show(&mut self, view: View) {
        for old in core::mem::take(&mut self.forward) {
            self.put_away(old);
        }
        if let Some(old) = self.view.replace(view) {
            let old = self.put_away(old);
            self.back.push(old);
            if self.back.len() > HISTORY {
                self.back.remove(0);
            }
        }
        self.show_title();
    }

    fn put_away(&mut self, mut view: View) -> View {
        self.old_pictures.extend(view.put_away());
        view
    }

    fn show_title(&mut self) {
        self.close_popup();
        self.hover.clear();
        self.is_dirty = true;
        let title = self.view.as_ref().map_or("", View::title);
        // The end has to fit, because the desktop knows this app by it. A page
        // could call itself "Settings" otherwise.
        let most = uno::windows::TITLE_SIZE - NAME.len();
        let title: String = title.chars().filter(|c| !c.is_control()).collect();
        let short = &title[..title.floor_char_boundary(most)];
        let _ = self.window.set_title(&format!("{short}{NAME}"));
    }

    fn go_back(&mut self) {
        self.stop_loading();
        if let Some(view) = &mut self.view
            && let Some(place) = view.before.pop()
        {
            view.goal = place;
            view.address.part.clear();
            self.is_dirty = true;
            return;
        }
        if let Some(view) = self.back.pop() {
            if let Some(old) = self.view.replace(view) {
                let old = self.put_away(old);
                self.forward.push(old);
            }
            self.show_title();
        }
    }

    fn go_forward(&mut self) {
        if let Some(view) = self.forward.pop() {
            self.stop_loading();
            if let Some(old) = self.view.replace(view) {
                let old = self.put_away(old);
                self.back.push(old);
            }
            self.show_title();
        }
    }

    fn reload(&mut self) {
        if self.loading.is_some() {
            self.stop_loading();
        } else if let Some(view) = &self.view {
            self.go_to(view.address.clone(), true);
        }
    }

    /// Gives back what threads and programs needed that have ended.
    fn end_old(&mut self) {
        end_threads(&mut self.old_downloads);
        end_threads(&mut self.old_pages);
        end_threads(&mut self.old_pictures);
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
        if let Some(view) = &mut self.view {
            let goal = view.goal.saturating_add(distance);
            view.goal = goal.clamp(0, view.last(height));
        }
    }

    /// Moves a part of the way to where scrolling goes.
    fn scroll_on(&mut self) -> Result<(), Error> {
        let height = self.page_height();
        let Some(view) = &mut self.view else {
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
        if let Some(view) = &mut self.view {
            view.fit(width as i32);
        }
        let now = uno::uptime();
        let bar = draw::Bar {
            field: &self.field,
            is_typing: self.is_typing,
            is_all_chosen: self.is_all_chosen,
            can_go: (
                !self.back.is_empty() || self.view.as_ref().is_some_and(|v| !v.before.is_empty()),
                !self.forward.is_empty(),
            ),
            loading: self
                .loading
                .as_ref()
                .map(|loading| (&loading.address, now - loading.since)),
        };
        // The page ends where the downloads start.
        let room = self.room().height as u32;
        let mut canvas = Canvas::new(&mut back[..(width * room) as usize], width, room);
        draw::draw(&mut canvas, &self.ui, self.view.as_ref(), &self.hover, &bar);
        if let Some(popup) = &self.popup {
            popup.draw(&mut canvas, &self.ui, &self.hover);
        }
        let area = self.window.area();
        let mut canvas = Canvas::new(back, width, height);
        shelf::draw(&mut canvas, &self.ui, &self.downloads, &self.hover);
        if let Some(dialog) = &self.asking {
            dialog.draw(&mut canvas, &self.ui, area, &shelf::CLOSING);
        }
        self.window.canvas().copy(area, back, width as usize);
        self.is_dirty = false;
        self.window.show_all()
    }
}
