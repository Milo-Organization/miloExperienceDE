//! Runs the scripts of one page: when they load, in which order they run, and what they
//! get to know about the world.

mod loader;
mod modules;
mod tasks;

use super::code::Built;
use super::library;
use super::page::{Page, SCRIPTS, SharedStorage, Wish};
use super::run::Engine;
use super::run::values::Value;
use crate::pages::tree::{Id, TOP, Tree, atom};
use crate::window::view::View;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use loader::Loader;
pub use loader::ScriptThread;
use modules::Modules;
pub use modules::Run;
pub use tasks::{Given, Task};
use uno::threads::{self, Thread};

/// How long a frame lasts.
const FRAME: u64 = 16;
/// How often to look at threads.
const LOAD: u64 = 10;
const FOREVER: u64 = 1000;
/// So many messages of one page go to the terminal.
const MOST_MESSAGES: usize = 200;

/// The parts of the engine that are scripts themselves, which only get read once.
pub struct Library {
    thread: Option<Thread<Moved>>,
    scripts: Vec<(String, Built)>,
}

struct Moved(Vec<(String, Built)>);
// SAFETY: The thread that reads the scripts keeps nothing of them.
unsafe impl Send for Moved {}

impl Library {
    /// Starts to read them.
    pub fn new() -> Self {
        let read = || Moved(library::read_scripts(SCRIPTS));
        Self {
            thread: threads::start_with_stack(library::READER_STACK, read).ok(),
            scripts: Vec::new(),
        }
    }

    fn scripts(&mut self) -> &[(String, Built)] {
        if let Some(thread) = self.thread.take() {
            self.scripts = thread.wait().0;
        }
        &self.scripts
    }
}

/// How far a page is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Reading,
    /// All scripts that it waits for ran.
    Ready,
    Complete,
}

/// The script that runs right now.
struct Running {
    node: Option<Id>,
    /// Elements only hear about scripts that came from somewhere.
    is_from_address: bool,
}

pub struct Scripts {
    engine: Box<Engine>,
    tasks: VecDeque<Task>,
    loader: Loader,
    modules: Modules,
    phase: Phase,
    running: Option<Running>,
    /// When the functions for the last frame ran.
    last_frame: u64,
    /// The version of the page, and how far it was scrolled, when something looked at
    /// the places of things.
    looked: (u64, i32),
    /// How far the page is scrolled and how large the window is, as far as it knows.
    told: (i32, (i32, i32)),
    /// When it had time for something the last time.
    pub worked: u64,
    said: usize,
}

impl Scripts {
    /// Finds the scripts of a page. Most pages have some.
    pub fn new(library: &mut Library, view: &mut View, storage: SharedStorage) -> Option<Self> {
        let document = view.document.as_ref()?;
        // Some pages only have a bit of script in an attribute, like "onclick".
        let mut names = document.tree.names.values();
        if !names.any(|name| &**name == "script" || name.starts_with("on")) {
            return None;
        }
        let mut page = Page::default();
        page.storage = storage;
        // The scripts of the engine already look at the page.
        core::mem::swap(&mut *page.view, view);
        let mut engine = Box::new(Engine::new(library.scripts(), page));
        let mut loader = Loader::default();
        let mut modules = Modules::default();
        loader.find(&mut engine, &mut modules);
        let tree = engine.page.tree();
        let pictures: Vec<Id> = every(tree, "img").collect();
        engine.page.awaited.extend(pictures);
        core::mem::swap(&mut *engine.page.view, view);
        let mut scripts = Self {
            engine,
            tasks: VecDeque::new(),
            loader,
            modules,
            phase: Phase::Reading,
            running: None,
            last_frame: 0,
            looked: (0, 0),
            told: (view.scroll, (view.window().width, view.window().height)),
            worked: 0,
            said: 0,
        };
        // Many sheets only count once a script in the element hears that they are there.
        for id in every(&view.document.as_ref()?.tree, "link") {
            let tree = &view.document.as_ref()?.tree;
            if tree.element(id).is_some_and(|link| link.has("onload")) {
                scripts.tasks.push_back(Task::event("load", Some(id)));
            }
        }
        scripts.say();
        Some(scripts)
    }

    /// Goes on with everything for a while.
    pub fn work(&mut self, view: &mut View, until: u64) {
        core::mem::swap(&mut *self.engine.page.view, view);
        self.engine.page.view.forced = 0;
        self.engine.pause_at = until;
        self.look_at_window();
        self.take_threads();
        self.engine.page.is_paused = false;
        self.engine.page.is_waiting = false;
        loop {
            if self.engine.is_busy() {
                self.engine.work(until);
                self.follow();
                if self.engine.is_busy() || uno::uptime() >= until {
                    break;
                }
            }
            if !self.start_next() {
                break;
            }
        }
        self.follow();
        self.say();
        core::mem::swap(&mut *self.engine.page.view, view);
    }

    /// Says so if the page is scrolled or has another size.
    fn look_at_window(&mut self) {
        let view = &self.engine.page.view;
        let window = (view.window().width, view.window().height);
        let old = core::mem::replace(&mut self.told, (view.scroll, window));
        if old.1 != window {
            self.tell(Task::event("resize", None));
        }
        if old.0 != self.told.0 && self.engine.page.hears("scroll") {
            self.tell(Task::event("scroll", None));
        }
    }

    /// Starts the next thing that has to happen. Returns whether there is one.
    fn start_next(&mut self) -> bool {
        self.engine.clean();
        if let Some(running) = self.running.take() {
            self.engine.page.script = None;
            self.engine.page.current = None;
            if running.is_from_address {
                self.tasks.push_front(Task::event("load", running.node));
            }
        }
        if let Some(task) = self.tasks.pop_front() {
            self.start_task(task);
            return true;
        }
        if self.load_next() || self.modules.step_imports(&mut self.engine) {
            return true;
        }
        let now = uno::uptime();
        let page = &mut self.engine.page;
        let timers = page.timers.iter().enumerate();
        let next = timers.min_by_key(|(_, timer)| timer.at);
        if let Some((place, timer)) = next
            && timer.at <= now
        {
            let function = timer.function;
            match timer.every {
                Some(every) => page.timers[place].at = now + every,
                None => {
                    page.timers.remove(place);
                }
            }
            let window = Value::Object(self.engine.global);
            self.engine.start_task(function, window, &[]);
            return true;
        }
        if page.is_seen
            && page.due.is_empty()
            && !page.frames.is_empty()
            && now >= self.last_frame + FRAME
        {
            self.last_frame = now;
            let frames = core::mem::take(&mut page.frames);
            page.due
                .extend(frames.into_iter().map(|(_, function)| function));
        }
        if let Some(function) = page.due.pop_front() {
            let time = Value::number(self.last_frame.saturating_sub(page.start) as f64);
            self.engine.start_task(function, Value::Undefined, &[time]);
            return true;
        }
        let view = &page.view;
        let look = (view.changes, view.scroll);
        if page.hears_layout && self.looked != look {
            self.looked = look;
            let helper = self.engine.helper("layout");
            self.engine.start_task(helper, Value::Undefined, &[]);
            return true;
        }
        false
    }

    /// Does what scripts asked for while they ran.
    fn follow(&mut self) {
        self.loader.take_new(&mut self.engine, &mut self.tasks);
        self.loader.start_requests(&mut self.engine);
        self.modules.take_imports(&mut self.engine);
        self.look_at_pictures();
    }

    /// Finds pictures that are there now, or will never be.
    fn look_at_pictures(&mut self) {
        let page = &mut self.engine.page;
        if page.awaited.is_empty() {
            return;
        }
        let mut done = Vec::new();
        let mut wanted = Vec::new();
        for &id in &page.awaited {
            match page.picture_state(id).2 {
                0 => {
                    // Nobody sees it, but the script wants to have it.
                    if !page.tree().is_shown(id) {
                        wanted.extend(page.document().image_of(id));
                    }
                }
                state => done.push((id, state)),
            }
        }
        wanted
            .iter()
            .for_each(|address| page.view.pictures.want(address, &page.view.address));
        for (id, state) in done {
            page.awaited.remove(&id);
            if page.document().image_of(id).is_some() {
                let kind = if state == 1 { "load" } else { "error" };
                self.tasks.push_back(Task::event(kind, Some(id)));
            }
        }
        let arrived = core::mem::take(&mut page.view.arrived);
        for id in arrived {
            self.tasks.push_back(Task::event("load", Some(id)));
        }
    }

    /// Writes down what scripts said.
    fn say(&mut self) {
        for message in core::mem::take(&mut self.engine.messages) {
            if self.said < MOST_MESSAGES {
                uno::println!("{message}");
            }
            self.said += 1;
        }
    }

    /// Does something listen to events of this kind? The page has to say it too,
    /// because scripts can also be in its attributes.
    pub fn hears(&self, tree: &Tree, kind: &str) -> bool {
        let page = &self.engine.page;
        page.heard.contains(&atom(kind))
            || tree.names.contains_key(&atom(&alloc::format!("on{kind}")))
    }

    /// Tells the page about something. If it did not hear of the last one of the same
    /// kind yet, this one takes its place.
    pub fn tell(&mut self, task: Task) {
        if task.is_act() {
            self.engine.page.acted = uno::uptime();
        }
        if let Some(last) = self.tasks.back_mut()
            && last.take_over(&task)
        {
            return;
        }
        self.tasks.push_back(task);
    }

    pub fn wishes(&mut self) -> Vec<Wish> {
        core::mem::take(&mut self.engine.page.wishes)
    }

    /// The answer to a question of the page.
    pub fn answer(&mut self, answer: bool) {
        self.engine.page.answer = Some(answer);
    }

    pub fn set_seen(&mut self, is_seen: bool) {
        if core::mem::replace(&mut self.engine.page.is_seen, is_seen) != is_seen {
            self.tell(Task::event("seen", None));
        }
    }

    /// Is the page still doing something that belongs to loading it?
    pub fn is_loading(&self) -> bool {
        self.phase != Phase::Complete
    }

    /// Are there scripts of the page itself that did not run yet?
    pub fn is_reading(&self) -> bool {
        self.phase == Phase::Reading
    }

    /// Does nobody know this page yet, because it only just started?
    pub fn is_passing(&self) -> bool {
        self.is_loading() && self.engine.page.acted == 0
    }

    /// How long nothing has to happen, in milliseconds.
    pub fn rest(&self) -> u64 {
        let page = &self.engine.page;
        if page.is_paused {
            return LOAD;
        }
        if self.engine.is_busy() || !self.tasks.is_empty() || !page.due.is_empty() {
            return 0;
        }
        let now = uno::uptime();
        let mut rest = FOREVER;
        if self.loader.is_loading() || self.modules.is_loading() || self.is_loading() {
            rest = LOAD;
        }
        if let Some(next) = page.timers.iter().map(|timer| timer.at).min() {
            rest = rest.min(next.saturating_sub(now));
        }
        if page.is_seen && !page.frames.is_empty() {
            rest = rest.min((self.last_frame + FRAME).saturating_sub(now));
        }
        rest
    }

    /// Threads that still run, for someone else to end.
    pub fn end(self) -> Vec<ScriptThread> {
        let mut threads = self.loader.end();
        threads.extend(self.modules.end());
        threads
    }
}

/// All elements of the page with a tag.
fn every(tree: &Tree, name: &'static str) -> impl Iterator<Item = Id> {
    tree.inside(TOP).filter(move |&id| tree.is(id, name))
}
