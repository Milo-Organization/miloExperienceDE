//! The window for Tailscale: it turns the connection on and off, shows the code for
//! signing in, and lists the other devices of the network.
//!
//!   run tailnet

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../shared/app.rs"]
mod app;
mod draw;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app::App;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::motion::Spring;
use uno::qr_code::QrCode;
use uno::screen::KeyEvent;
use uno::tailscale::{self, field};
use uno::widgets::{Dialog, Hover, Kind, Question, Ui};
use uno::windows::{Event, Window};
use uno::{Ending, Error, keys, users};

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

/// How often to look for news, in milliseconds.
const EVERY: u64 = 1000;
/// How long the program in the background may take for an answer.
const PATIENCE: u64 = 1000;

const LEAVE: Question = Question {
    icon: Some(Icon::LOG_OUT),
    title: "Leave the network?",
    text: "Other devices cannot reach this one any more, until someone signs in again.",
    buttons: &[("Cancel", Kind::Text), ("Leave", Kind::Filled)],
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Switch,
    /// The place in the list, where this device is the first one.
    Device(usize),
    Link,
    Leave,
    ScrollBar,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Off,
    Connecting,
    /// Someone has to open a link.
    SignIn,
    On,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub address: String,
    /// What to say about it.
    pub text: String,
    pub is_online: bool,
}

/// What the program in the background says.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Model {
    pub state: State,
    pub problem: String,
    pub link: String,
    pub network: String,
    pub devices: Vec<Device>,
}

struct Tailnet {
    model: Model,
    code: Option<QrCode>,
    /// How far on the switch is, from 0 to 256.
    switch: Spring,
    hover: Hover<Target>,
    first: usize,
    asking: Option<Dialog>,
    /// What happened last, at the bottom.
    message: String,
    size: Area,
}

fn main(_: &str) {
    let result = Window::new("Tailscale", 520, 600).and_then(|window| {
        let mut tailnet = Tailnet {
            model: Model::default(),
            code: None,
            switch: Spring::new(0, 90, 600),
            hover: Hover::default(),
            first: 0,
            asking: None,
            message: String::new(),
            size: window.area(),
        };
        app::run(window, &mut tailnet, EVERY)
    });
    if let Err(error) = result {
        uno::println!("this did not work: {error}");
        uno::exit(1);
    }
}

impl Model {
    fn read() -> Result<Self, Error> {
        let mut buffer = vec![0; tailscale::MAX_ANSWER];
        let status = match tailscale::ask("status", &mut buffer, PATIENCE) {
            Err(Error::NotFound) => return Ok(Self::default()),
            status => status?,
        };
        let state = match field(status, "state") {
            "on" => State::On,
            "sign-in" => State::SignIn,
            "connecting" => State::Connecting,
            _ => State::Off,
        };
        let mut devices = Vec::new();
        if state == State::On {
            devices.push(Device {
                name: field(status, "name").into(),
                address: field(status, "address").into(),
                text: "This device".into(),
                is_online: true,
            });
        }
        devices.extend(tailscale::devices(status).map(|device| {
            let way = match (device.way, device.is_online) {
                ("", true) => "Online".into(),
                ("", false) => "Offline".into(),
                ("direct", _) => "Connected directly".into(),
                (way, _) => format!("Connected, {way}"),
            };
            Device {
                name: device.name.into(),
                address: device.address.into(),
                text: if device.system.is_empty() {
                    way
                } else {
                    format!("{way}, {}", device.system)
                },
                is_online: device.is_online || !device.way.is_empty(),
            }
        }));
        // Those that can be reached are more interesting.
        devices.sort_by_key(|device| !device.is_online);
        Ok(Self {
            state,
            problem: field(status, "problem").into(),
            link: field(status, "link").into(),
            network: field(status, "network").into(),
            devices,
        })
    }
}

impl App for Tailnet {
    fn draw(&mut self, canvas: &mut Canvas, ui: &Ui) {
        self.size = canvas.area();
        self.draw_all(canvas, ui);
        if let Some(asking) = &self.asking {
            asking.draw(canvas, ui, self.size, &LEAVE);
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
            Event::Mouse { x, y, buttons } => return self.point(x, y, buttons, window),
            Event::Focus(false) => self.hover.clear(),
            _ => return false,
        }
        true
    }

    fn refresh(&mut self) -> bool {
        // Without an answer in time, what was there before stays.
        let Ok(model) = Model::read() else {
            return false;
        };
        if model == self.model {
            return false;
        }
        if model.link != self.model.link {
            self.code = QrCode::new(model.link.as_bytes()).filter(|_| !model.link.is_empty());
        }
        if model.state != self.model.state {
            self.message.clear();
        }
        let is_on = model.state != State::Off;
        self.switch.go_to(if is_on { 256 } else { 0 });
        self.model = model;
        true
    }

    fn step(&mut self, milliseconds: u32) -> bool {
        let moves = self.switch.step(milliseconds);
        let asking = self.asking.as_mut();
        asking.is_some_and(|asking| asking.step(milliseconds)) || moves
    }
}

impl Tailnet {
    fn point(&mut self, x: i32, y: i32, buttons: u8, window: &mut Window) -> bool {
        if let Some(asking) = &mut self.asking {
            let (changed, clicked) = asking.point(self.size, &LEAVE, (x, y), buttons);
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
        let copied = match clicked {
            Some(Target::Switch) => {
                self.turn();
                return true;
            }
            Some(Target::Leave) => {
                self.asking = Some(Dialog::asking(0));
                return true;
            }
            Some(Target::Link) => self.model.link.clone(),
            Some(Target::Device(place)) => match self.model.devices.get(place) {
                Some(device) => device.address.clone(),
                None => return changed,
            },
            _ => return changed,
        };
        self.message = match window.copy(&copied) {
            Ok(()) => format!("Copied {copied}"),
            Err(error) => error.to_string(),
        };
        true
    }

    fn press(&mut self, key: KeyEvent) {
        if let Some(asking) = &mut self.asking {
            if let Some(button) = asking.press(key, &LEAVE) {
                self.answer(button);
            }
            return;
        }
        match key.code {
            keys::UP => self.first = self.list().1.first.saturating_sub(1),
            keys::DOWN => {
                let (_, scroll) = self.list();
                let last = scroll.total.saturating_sub(scroll.shown);
                self.first = (scroll.first + 1).min(last);
            }
            _ if key.code == keys::ENTER || key.character == ' ' => self.turn(),
            _ => {}
        }
    }

    /// Turns it on or off.
    fn turn(&mut self) {
        let is_off = self.model.state == State::Off;
        let mut buffer = [0; 64];
        let result = if is_off {
            tailscale::start().and_then(|()| tailscale::ask("up", &mut buffer, PATIENCE))
        } else {
            tailscale::ask("down", &mut buffer, PATIENCE)
        };
        self.message = match result {
            Ok(_) => String::new(),
            Err(Error::NotAllowed) => "Someone with root has to allow this first".into(),
            Err(error) => error.to_string(),
        };
        self.refresh();
    }

    fn answer(&mut self, button: usize) {
        self.asking = None;
        if button != 1 {
            return;
        }
        // Only root may do this, so another program asks for that.
        let left = users::start_with_sudo("tailscale", "sign-out").and_then(|it| it.wait());
        self.refresh();
        self.message = match left {
            Ok(Ending::Exited(0)) => "This device has left the network".into(),
            Ok(_) | Err(Error::NotAllowed) => "This device stays in the network".into(),
            Err(error) => error.to_string(),
        };
    }
}
