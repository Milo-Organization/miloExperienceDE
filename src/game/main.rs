//! Milo runs, and jumps over whatever is in his way. Bones are good.
//!
//!   run game

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../shared/app.rs"]
mod app;
mod draw;
mod milo;
#[path = "../shared/picture/mod.rs"]
#[allow(dead_code)]
mod picture;
#[path = "../shared/scale.rs"]
mod scale;
mod sounds;
mod world;

use alloc::format;
use alloc::string::String;
use app::App;
use milo::Milo;
use sounds::{Sound, Speaker};
use uno::drawing::{Area, Canvas};
use uno::screen::KeyEvent;
use uno::widgets::Ui;
use uno::windows::{Event, Window};
use uno::{files, keys, users};
use world::{Happened, World};

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

/// Where the best score is kept, in the folder of the user.
const FOLDER: &str = "/settings";
const PATH: &str = "/settings/game.txt";
/// After running into something, a key only counts after this many milliseconds.
const PAUSE: u32 = 450;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nobody has jumped yet.
    Ready,
    Running,
    Paused,
    /// For how long, in milliseconds.
    Over(u32),
}

struct Game {
    state: State,
    world: World,
    milo: Milo,
    speaker: Speaker,
    best: u32,
    /// The last run was better than all before.
    is_record: bool,
    /// The mouse button is down.
    is_held: bool,
}

fn main(_: &str) {
    let result = Window::new("Milo Run", 860, 440).and_then(|window| {
        let mut game = Game {
            state: State::Ready,
            world: World::new(window.width()),
            milo: Milo::new(),
            speaker: Speaker::new(),
            best: load(),
            is_record: false,
            is_held: false,
        };
        app::run(window, &mut game, uno::FOREVER / 2)
    });
    if let Err(error) = result {
        uno::println!("this did not work: {error}");
        uno::exit(1);
    }
}

fn load() -> u32 {
    let path = String::from(users::home().as_str()) + PATH;
    let mut bytes = [0; 16];
    let length = files::read(&path, 0, &mut bytes).unwrap_or(0);
    let text = str::from_utf8(&bytes[..length.min(16)]).unwrap_or("");
    text.trim().parse().unwrap_or(0)
}

fn save(best: u32) {
    let home = String::from(users::home().as_str());
    // It usually is there already, and then this fails without harm.
    let _ = files::make_folder(&(home.clone() + FOLDER));
    // Without room on the disk, the score just lasts until the window closes.
    let _ = files::write(&(home + PATH), format!("{best}\n").as_bytes());
}

impl App for Game {
    fn draw(&mut self, canvas: &mut Canvas, ui: &Ui) {
        self.draw_all(canvas, ui);
    }

    fn react(&mut self, event: Event, window: &mut Window) -> bool {
        self.world.width = window.width();
        match event {
            Event::Key(key) => return self.press(key),
            Event::Mouse { buttons, .. } => {
                let is_down = buttons & 1 != 0;
                let before = core::mem::replace(&mut self.is_held, is_down);
                match (before, is_down) {
                    (false, true) => self.jump(),
                    (true, false) => self.world.let_go(),
                    _ => return false,
                }
            }
            // Nobody should lose because of another window.
            Event::Focus(false) if self.state == State::Running => self.state = State::Paused,
            _ => return false,
        }
        true
    }

    fn step(&mut self, milliseconds: u32) -> bool {
        match &mut self.state {
            State::Ready | State::Paused => return false,
            State::Over(time) => {
                *time = time.saturating_add(milliseconds);
                // He still falls down to the ground.
                self.world.fall(milliseconds);
                return *time < PAUSE * 2;
            }
            State::Running => {}
        }
        for happened in self.world.run(milliseconds).into_iter().flatten() {
            match happened {
                Happened::Bone => self.speaker.play(Sound::Bone),
                Happened::Hundred => self.speaker.play(Sound::Hundred),
                Happened::Crash => {
                    self.speaker.play(Sound::Crash);
                    self.state = State::Over(0);
                    let score = self.world.score();
                    self.is_record = score > self.best;
                    if self.is_record {
                        self.best = score;
                        save(score);
                    }
                }
            }
        }
        true
    }
}

impl Game {
    fn press(&mut self, key: KeyEvent) -> bool {
        let is_jump = matches!(key.code, keys::UP | keys::ENTER) || key.character == ' ';
        if !key.is_pressed {
            if is_jump || key.code == SPACE {
                self.world.let_go();
            }
            return false;
        }
        match key.code {
            _ if is_jump => {
                // Holding the key down presses it again and again.
                if !self.world.is_held {
                    self.jump();
                }
            }
            keys::DOWN => self.world.drop_down(),
            _ if matches!(key.character, 'p' | 'P') || key.code == keys::ESCAPE => {
                self.state = match self.state {
                    State::Running => State::Paused,
                    State::Paused => State::Running,
                    other => other,
                };
            }
            _ if matches!(key.character, 'm' | 'M') => {
                self.speaker.is_off = !self.speaker.is_off;
            }
            _ => return false,
        }
        true
    }

    fn jump(&mut self) {
        match self.state {
            State::Over(time) if time < PAUSE => return,
            State::Over(_) => {
                self.world = World::new(self.world.width);
                self.is_record = false;
            }
            _ => {}
        }
        self.state = State::Running;
        if self.world.jump() {
            self.speaker.play(Sound::Jump);
        }
    }

    /// The height of the ground, from the top of the window.
    fn ground(area: Area) -> i32 {
        area.height - (area.height / 5).clamp(40, 110)
    }
}

/// The key code of the space bar, which types nothing when it is let go.
const SPACE: u16 = 0x39;
