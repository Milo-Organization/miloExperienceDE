//! Starting programs, and what they send to their windows.

use super::{Desktop, Started};
use crate::frames::window::{Flight, HEADER, Window};
use crate::look::scene::layer;
use crate::panels::apps;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use uno::channels::{Offer, SharedMemory};
use uno::screen::Wait;
use uno::windows::{self, Event, REQUEST_SIZE, Request};
use uno::{Error, Program};

/// Everything has to fit into one call of `Wait::any`.
const MOST: usize = 100;
/// A window that connects later than this after a program started is not
/// its first one.
const PATIENCE: u64 = 20_000;

impl Desktop {
    pub fn start(&mut self, name: &str, argument: &str) {
        let app = apps::by_program(name, argument).unwrap_or(apps::TERMINAL);
        match Program::start(name, argument) {
            Ok(program) if self.programs.len() < MOST => self.programs.push(Started {
                program,
                app,
                since: uno::uptime(),
                has_window: false,
            }),
            Ok(_) => self.say(Some(app), "too many programs are running".into()),
            Err(error) => self.say(Some(app), format!("cannot start {name}: {error}")),
        }
    }

    pub fn end_programs(&mut self) {
        let mut place = 0;
        while place < self.programs.len() {
            if Wait::any(&[self.programs[place].program.ended()], 0).is_ok() {
                let started = self.programs.swap_remove(place);
                if started.program.wait() == Ok(uno::Ending::Crashed) {
                    let name = apps::ALL[started.app].name;
                    self.say(Some(started.app), format!("{name}: a program crashed"));
                }
            } else {
                place += 1;
            }
        }
    }

    pub fn accept(&mut self, offer: &Offer) {
        while let Ok(channel) = offer.accept(0) {
            if self.windows.len() >= MOST {
                continue;
            }
            let now = uno::uptime();
            // Programs do not say which one they are. It is most likely the
            // one that has waited longest for its window.
            let started = self
                .programs
                .iter_mut()
                .filter(|started| !started.has_window && now < started.since + PATIENCE)
                .min_by_key(|started| started.since);
            let app = match started {
                Some(started) => {
                    started.has_window = true;
                    started.app
                }
                None => apps::TERMINAL,
            };
            self.last_id += 1;
            self.windows
                .insert(0, Window::new(self.last_id, channel, app));
        }
    }

    pub fn read_requests(&mut self) {
        /// Nobody should be able to keep the desktop busy.
        const AT_ONCE: usize = 64;

        let ids: Vec<u64> = self.windows.iter().map(|window| window.id).collect();
        for id in ids {
            for _ in 0..AT_ONCE {
                let Some(place) = self.place_of(id) else {
                    break;
                };
                let window = &mut self.windows[place];
                let buffer = &mut window.request[window.length..];
                match window.channel.receive(buffer, 0) {
                    Ok(count) if count > 0 => window.length += count,
                    Err(Error::TimedOut) => break,
                    _ => {
                        self.remove(id);
                        break;
                    }
                }
                if window.length == REQUEST_SIZE {
                    window.length = 0;
                    let request = Request::from_bytes(&window.request);
                    let is_good = request.is_some_and(|request| self.answer(place, request));
                    if !is_good {
                        self.remove(id);
                        break;
                    }
                }
            }
        }
    }

    /// Does what a program asks for. Returns whether that makes sense.
    fn answer(&mut self, place: usize, request: Request) -> bool {
        match request {
            Request::Pixels {
                width,
                height,
                secret,
            } => {
                let Some(pages) = windows::pages_for(width, height) else {
                    return false;
                };
                let memory = match SharedMemory::attach(secret) {
                    Ok(memory) if memory.len() / uno::PAGE_SIZE >= pages => memory,
                    // It is so fast that there is a newer size already.
                    Err(Error::NotFound) => return true,
                    _ => return false,
                };
                self.pixels(place, (width as i32, height as i32), memory);
            }
            Request::Show(area) => {
                let window = &self.windows[place];
                if window.is_visible() {
                    let area = if window.flight.is_some() {
                        window.reach()
                    } else {
                        area.moved(window.content.x, window.content.y)
                            .overlap(&window.content)
                    };
                    self.scene.damage(area, layer::WINDOWS);
                }
            }
            Request::Title(title) => {
                let end = title.iter().position(|&byte| byte == 0);
                let title = &title[..end.unwrap_or(title.len())];
                let window = &mut self.windows[place];
                window.title = String::from_utf8_lossy(title).into_owned();
                let header = window.header();
                if let Some(app) = apps::by_title(&window.title)
                    && window.app != app
                {
                    window.app = app;
                    self.windows_changed();
                }
                self.scene.damage(header, layer::WINDOWS);
            }
            Request::Copy { length, secret } => {
                if let Ok(memory) = SharedMemory::attach(secret) {
                    self.copied = Some((memory, length));
                }
            }
            Request::Paste => {
                if let Some((memory, length)) = &self.copied {
                    self.windows[place].tell(Event::Copied {
                        length: *length,
                        secret: memory.secret(),
                    });
                }
            }
        }
        true
    }

    /// The window has new pixels, maybe with another size.
    fn pixels(&mut self, place: usize, size: (i32, i32), memory: SharedMemory) {
        let room = self.room();
        let window = &mut self.windows[place];
        let is_new = window.memory.is_none();
        let before = window.reach();
        window.content.width = size.0;
        window.content.height = size.1;
        window.memory = Some(memory);
        if !is_new {
            let after = window.reach();
            self.scene.damage(before, layer::WINDOWS);
            self.scene.damage(after, layer::WINDOWS);
            return;
        }
        // Every one a bit further to the bottom right.
        let step = (window.id % 8) as i32 * 30;
        let frame = window.frame();
        let free = |all: i32, size: i32| ((all - size) / 3 + step).min(all - size).max(0);
        window.content.x = room.x + free(room.width, frame.width);
        window.content.y = room.y + free(room.height, frame.height) + HEADER;
        window.tell(Event::Look(self.look));
        // One that is larger than the room for it gets asked to fit.
        let (width, height) = (room.width, room.height - HEADER);
        if size.0 > width || size.1 > height {
            window.tell(Event::Resize {
                width: size.0.min(width).max(1) as u32,
                height: size.1.min(height).max(1) as u32,
            });
        }
        window.flight = Some(Flight::open(window.frame()));
        let id = window.id;
        self.raise(id);
        self.windows_changed();
    }
}
