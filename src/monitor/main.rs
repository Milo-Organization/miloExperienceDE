//! The task manager: what is running, how much of the processor and the memory it
//! uses, and a way to stop it.
//!
//!   run monitor

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../shared/app.rs"]
mod app;
mod draw;
mod tasks;

use alloc::format;
use alloc::string::{String, ToString};
use app::App;
use tasks::{Order, Tasks};
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::screen::KeyEvent;
use uno::widgets::{Dialog, Hover, Kind, Question, Ui};
use uno::windows::{Event, Window};
use uno::{Error, keys, system, users};

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

/// How often to measure, in milliseconds.
const EVERY: u64 = 1000;

/// The things that the pointer can be over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Sort(Order),
    /// The number of a task.
    Task(u64),
    Stop,
    ScrollBar,
}

/// The question whether to stop something.
struct Asking {
    id: u64,
    dialog: Dialog,
    title: String,
    text: &'static str,
}

impl Asking {
    fn question(&self) -> Question<'_> {
        Question {
            icon: Some(Icon::CLOSE),
            title: &self.title,
            text: self.text,
            buttons: &[("Cancel", Kind::Text), ("Stop", Kind::Filled)],
        }
    }
}

struct Monitor {
    tasks: Tasks,
    /// The task that someone clicked.
    chosen: Option<u64>,
    /// The first row of the list that is shown.
    first: usize,
    hover: Hover<Target>,
    asking: Option<Asking>,
    /// What happened last, at the bottom.
    message: String,
    size: Area,
}

fn main(_: &str) {
    let result = Window::new("Task manager", 760, 560).and_then(|window| {
        let mut monitor = Monitor {
            tasks: Tasks::new(),
            chosen: None,
            first: 0,
            hover: Hover::default(),
            asking: None,
            message: String::new(),
            size: window.area(),
        };
        app::run(window, &mut monitor, EVERY)
    });
    if let Err(error) = result {
        uno::println!("this did not work: {error}");
        uno::exit(1);
    }
}

impl App for Monitor {
    fn draw(&mut self, canvas: &mut Canvas, ui: &Ui) {
        self.size = canvas.area();
        self.draw_all(canvas, ui);
        if let Some(asking) = &self.asking {
            let question = asking.question();
            asking.dialog.draw(canvas, ui, self.size, &question);
        }
    }

    fn react(&mut self, event: Event, window: &mut Window) -> bool {
        self.size = window.area();
        match event {
            Event::Key(key) if key.is_pressed => self.press(key),
            Event::Wheel(lines) => {
                let (_, scroll) = self.list();
                let last = scroll.total.saturating_sub(scroll.shown);
                self.first = scroll.first.saturating_add_signed(lines as isize).min(last);
            }
            Event::Mouse { x, y, buttons } => return self.point(x, y, buttons),
            Event::Focus(false) => self.hover.clear(),
            _ => return false,
        }
        true
    }

    fn refresh(&mut self) -> bool {
        self.tasks.measure();
        // It may have ended by itself.
        if self.chosen.is_some_and(|id| self.tasks.find(id).is_none()) {
            self.chosen = None;
        }
        true
    }

    fn step(&mut self, milliseconds: u32) -> bool {
        let asking = self.asking.as_mut();
        asking.is_some_and(|asking| asking.dialog.step(milliseconds))
    }
}

impl Monitor {
    fn point(&mut self, x: i32, y: i32, buttons: u8) -> bool {
        if let Some(mut asking) = self.asking.take() {
            let mut dialog = asking.dialog.clone();
            let question = asking.question();
            let (changed, clicked) = dialog.point(self.size, &question, (x, y), buttons);
            asking.dialog = dialog;
            self.asking = Some(asking);
            if let Some(button) = clicked {
                self.answer(button);
            }
            return changed;
        }
        let under = self.target(x, y);
        let (mut changed, clicked) = self.hover.update(under, buttons);
        if self.hover.held() == Some(Target::ScrollBar) {
            let bar = self.bar();
            let (_, scroll) = self.list();
            let half = scroll.thumb(bar).height / 2;
            let first = scroll.first_at(bar, y - half);
            changed |= first != self.first;
            self.first = first;
        }
        match clicked {
            Some(Target::Sort(order)) => self.tasks.sort_by(order),
            Some(Target::Task(id)) => {
                self.chosen = Some(id);
                self.message.clear();
            }
            Some(Target::Stop) => self.ask(),
            _ => return changed,
        }
        true
    }

    fn press(&mut self, key: KeyEvent) {
        if let Some(mut asking) = self.asking.take() {
            let mut dialog = asking.dialog.clone();
            let button = dialog.press(key, &asking.question());
            asking.dialog = dialog;
            self.asking = Some(asking);
            if let Some(button) = button {
                self.answer(button);
            }
            return;
        }
        match key.code {
            keys::UP => self.choose_next(false),
            keys::DOWN => self.choose_next(true),
            keys::DELETE => self.ask(),
            keys::ESCAPE => self.chosen = None,
            _ => {}
        }
    }

    fn choose_next(&mut self, is_down: bool) {
        let all = &self.tasks.all;
        let place = all.iter().position(|task| Some(task.id) == self.chosen);
        let next = match (place, is_down) {
            (None, _) => 0,
            (Some(place), true) => (place + 1).min(all.len().saturating_sub(1)),
            (Some(place), false) => place.saturating_sub(1),
        };
        self.chosen = all.get(next).map(|task| task.id);
        // It has to be in sight.
        let (_, scroll) = self.list();
        let least = (next + 1).saturating_sub(scroll.shown);
        self.first = scroll.first.clamp(least, next.max(least));
    }

    fn ask(&mut self) {
        let Some(task) = self.chosen.and_then(|id| self.tasks.find(id)) else {
            return;
        };
        if !task.is_program {
            self.message = "This is a part of the kernel, and always runs".into();
            return;
        }
        self.asking = Some(Asking {
            id: task.id,
            dialog: Dialog::asking(0),
            title: format!("Stop “{}”?", task.name),
            text: if task.name == "desktop" {
                "This is the desktop. All windows close, and you have to sign in again."
            } else {
                "Anything in it that is not saved is lost."
            },
        });
    }

    fn answer(&mut self, button: usize) {
        let Some(asking) = self.asking.take().filter(|_| button == 1) else {
            return;
        };
        let mut result = system::stop(asking.id);
        if result == Err(Error::NotAllowed) && !users::who().has_root {
            // It belongs to someone else, or has root.
            result = users::sudo("stop a program that is not yours")
                .and_then(|()| system::stop(asking.id));
        }
        self.message = match result {
            // Stopping takes a moment, so it can still be in the list.
            Ok(()) => "It has to end now".into(),
            Err(Error::NotFound) => "It has already ended".into(),
            Err(Error::NotAllowed) => "Only root may stop this one".into(),
            Err(error) => error.to_string(),
        };
    }
}
