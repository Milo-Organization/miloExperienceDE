//! One tab: the page in it, the ones before and after, and what is loading.

use super::view::View;
use crate::pages::address::Address;
use crate::pages::fetch::Answer;
use crate::pages::load::{self, Content, Loaded, PageThread, PictureThread};
use crate::script::runner::ScriptThread;
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::threads::Thread;
use uno::widgets::TextField;

/// How many pages "back" can return to.
const HISTORY: usize = 20;
/// How many of them, in both directions, keep their scripts.
const WITH_SCRIPTS: usize = 2;
const EMPTY: &str = "New tab";

pub struct Loading {
    pub address: Address,
    pub thread: PageThread,
    pub since: u64,
    /// The same page once more, which stays where it is.
    pub is_again: bool,
    /// It takes the place of the page before, which "back" does not return to.
    pub is_instead: bool,
}

/// Threads that nobody waits for any more, but which have to end.
#[derive(Default)]
pub struct Rest {
    pub pages: Vec<PageThread>,
    pub pictures: Vec<PictureThread>,
    pub scripts: Vec<ScriptThread>,
    pub sounds: Vec<Thread<()>>,
}

impl Rest {
    /// Ends the scripts of a page. It has to load again if someone returns to it.
    fn end_scripts(&mut self, view: &mut View) {
        if let Some(scripts) = view.scripts.take() {
            self.scripts.extend(scripts.end());
            view.is_stale = true;
        }
    }

    /// Nobody can return to this page any more.
    fn end(&mut self, mut view: View) {
        self.pictures.extend(view.put_away());
        self.sounds.extend(view.sounds.put_away());
        self.end_scripts(&mut view);
    }
}

/// How large the page is, and whether everything else is dark.
#[derive(Clone, Copy)]
pub struct Room {
    pub width: i32,
    pub height: i32,
    pub is_dark: bool,
}

/// What came out of loading.
pub enum Taken {
    Nothing,
    Page,
    /// Something to save. The page before stays open.
    File(Box<Answer>),
}

pub struct Tab {
    pub id: u32,
    /// The group that it belongs to.
    pub group: Option<u32>,
    /// The tab with the link that opened this one.
    pub opener: Option<u32>,
    /// When someone looked at it last.
    pub used: u64,
    pub view: Option<View>,
    pub back: Vec<View>,
    pub forward: Vec<View>,
    pub loading: Option<Loading>,
    /// What gets typed as the address.
    pub field: TextField,
    pub is_typing: bool,
    pub is_all_chosen: bool,
    /// What the page wants to ask, and whether that needs a yes or a no.
    pub question: Option<(String, bool)>,
}

impl Tab {
    pub fn new(id: u32, group: Option<u32>) -> Self {
        Self {
            id,
            group,
            opener: None,
            used: 0,
            view: None,
            back: Vec::new(),
            forward: Vec::new(),
            loading: None,
            field: TextField::default(),
            is_typing: true,
            is_all_chosen: false,
            question: None,
        }
    }

    pub fn title(&self) -> &str {
        match (&self.view, &self.loading) {
            (Some(view), _) => view.title(),
            (None, Some(loading)) => &loading.address.host,
            _ => EMPTY,
        }
    }

    /// The address that it has, or soon will have.
    pub fn address(&self) -> Option<&Address> {
        let loading = self.loading.as_ref().map(|loading| &loading.address);
        loading.or_else(|| self.view.as_ref().map(|view| &view.address))
    }

    /// `from` is the page that wants to go there, or nothing if someone typed it.
    pub fn go_to(
        &mut self,
        address: Address,
        from: Option<Address>,
        is_again: bool,
        height: i32,
        rest: &mut Rest,
    ) {
        self.stop_loading(rest);
        self.is_typing = false;
        if let Some(view) = &mut self.view
            && !is_again
            && !address.part.is_empty()
            && view.address.is_same_page(&address)
        {
            let place = view.place();
            view.before.push(place);
            view.after.clear();
            let before = view.address.to_string();
            view.go_to_part(&address.part, height);
            view.state = 0;
            view.go_on_at(address);
            view.tell_moved(before);
            return;
        }
        self.load(address, None, from, is_again, rest);
    }

    /// Asks a server for a page. `answer` is what a form sends to it.
    pub fn load(
        &mut self,
        address: Address,
        answer: Option<String>,
        from: Option<Address>,
        is_again: bool,
        rest: &mut Rest,
    ) {
        self.stop_loading(rest);
        match load::page(address.clone(), answer, from) {
            Ok(thread) => {
                self.loading = Some(Loading {
                    address,
                    thread,
                    since: uno::uptime(),
                    is_again,
                    is_instead: false,
                });
            }
            Err(error) => self.fail(address, error.to_string(), rest),
        }
    }

    /// Says why a page did not open.
    pub fn fail(&mut self, address: Address, problem: String, rest: &mut Rest) {
        let content = Err(problem);
        self.show(View::new(Loaded { address, content }), rest);
    }

    /// Returns whether something was loading.
    pub fn stop_loading(&mut self, rest: &mut Rest) -> bool {
        let loading = self.loading.take();
        let is_loading = loading.is_some();
        rest.pages.extend(loading.map(|loading| loading.thread));
        is_loading
    }

    /// Takes a page that is there now.
    pub fn take_page(&mut self, room: Room, rest: &mut Rest) -> Taken {
        let is_done = |loading: &mut Loading| loading.thread.is_done();
        let Some(loading) = self.loading.take_if(is_done) else {
            return Taken::Nothing;
        };
        let part = loading.address.part;
        let loaded = match loading.thread.wait() {
            Loaded {
                content: Ok(Content::File(answer)),
                ..
            } => return Taken::File(answer),
            loaded => loaded,
        };
        let mut view = View::new(loaded);
        view.fit(room.width, room.height, room.is_dark);
        self.question = None;
        let is_again = loading.is_again && self.view.is_some();
        if !is_again && !part.is_empty() {
            view.go_to_part(&part, room.height);
        }
        view.scroll = view.goal;
        if is_again || loading.is_instead {
            if let Some(old) = self.view.take() {
                if is_again {
                    view.scroll = old.scroll.clamp(0, view.last(room.height));
                    view.goal = view.scroll;
                }
                rest.end(old);
            }
            self.view = Some(view);
        } else {
            self.show(view, rest);
        }
        Taken::Page
    }

    /// Opens a new page. "Back" returns to the one before.
    pub fn show(&mut self, view: View, rest: &mut Rest) {
        for old in core::mem::take(&mut self.forward) {
            rest.end(old);
        }
        if let Some(old) = self.view.replace(view) {
            self.back.push(put_away(old, rest));
            if self.back.len() > HISTORY {
                let old = self.back.remove(0);
                rest.end(old);
            }
            self.keep_few(rest);
        }
    }

    /// Scripts need much memory, so only the nearest pages keep theirs.
    fn keep_few(&mut self, rest: &mut Rest) {
        for list in [&mut self.back, &mut self.forward] {
            for view in list.iter_mut().rev().skip(WITH_SCRIPTS) {
                rest.end_scripts(view);
            }
        }
    }

    /// Loads a page again whose scripts are gone.
    pub fn refresh(&mut self, rest: &mut Rest) {
        let view = self.view.as_ref().filter(|view| view.is_stale);
        if let Some(address) = view.map(|view| view.address.clone()) {
            self.load(address, None, None, true, rest);
        }
    }

    pub fn can_go(&self) -> (bool, bool) {
        let view = self.view.as_ref();
        let is_before = view.is_some_and(|view| !view.before.is_empty());
        let is_after = view.is_some_and(|view| !view.after.is_empty());
        (
            is_before || !self.back.is_empty(),
            is_after || !self.forward.is_empty(),
        )
    }

    pub fn go_back(&mut self, rest: &mut Rest) {
        self.stop_loading(rest);
        if self.view.as_mut().is_some_and(|view| view.go_along(-1)) {
            return;
        }
        if let Some(view) = self.back.pop()
            && let Some(old) = self.view.replace(view)
        {
            self.forward.push(put_away(old, rest));
            self.keep_few(rest);
            self.refresh(rest);
        }
    }

    pub fn go_forward(&mut self, rest: &mut Rest) {
        if self.view.as_mut().is_some_and(|view| view.go_along(1)) {
            self.stop_loading(rest);
            return;
        }
        if let Some(view) = self.forward.pop() {
            self.stop_loading(rest);
            if let Some(old) = self.view.replace(view) {
                self.back.push(put_away(old, rest));
            }
            self.keep_few(rest);
            self.refresh(rest);
        }
    }

    /// Stops everything, but keeps what it takes to open this tab again.
    pub fn close(&mut self, rest: &mut Rest) {
        // A page that was still on its way loads again later.
        let address = self.loading.as_ref().map(|loading| loading.address.clone());
        self.stop_loading(rest);
        if let Some(address) = address.filter(|_| self.view.is_none()) {
            self.field = TextField::new(&address.to_string());
        }
        self.view = self.view.take().map(|view| put_away(view, rest));
        for view in self
            .view
            .iter_mut()
            .chain(&mut self.back)
            .chain(&mut self.forward)
        {
            rest.end_scripts(view);
        }
    }
}

fn put_away(mut view: View, rest: &mut Rest) -> View {
    rest.pictures.extend(view.put_away());
    rest.sounds.extend(view.sounds.put_away());
    view
}
