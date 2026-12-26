//! The desktop as the guard of the kernel: it lets people sign in, locks the
//! screen, and asks whether a program may have root.

use super::Desktop;
use crate::door::{self, Door, Order};
use crate::frames::asking::Asking;
use crate::look::scene::layer;
use crate::panels::choices::Choices;
use alloc::string::String;
use uno::Error;
use uno::drawing::{Area, Canvas};
use uno::keys;
use uno::screen::{KeyEvent, Mouse, Wait};
use uno::system;
use uno::users::{self, NOBODY, guard};
use uno::widgets::Ui;

const NOBODY_IN: u16 = NOBODY as u16;

/// What the desktop knows about who uses it.
pub struct Guard {
    /// The kernel lets this desktop do all this. It does not if someone has started
    /// it by hand in another program.
    is_on: bool,
    pub user: u16,
    /// Shown below the logo.
    pub name: String,
    /// While this is there, nothing else is shown, and nothing else gets keys.
    pub door: Option<Door>,
    /// The question of sudo that is on the screen.
    asking: Option<Asking>,
    /// The last question of the kernel, or zero.
    known: u64,
    /// What to start after someone has signed in, as names with commas.
    waiting: String,
    /// Something moved, so that its last step gets shown.
    has_moved: bool,
}

impl Guard {
    pub fn new() -> Self {
        let is_on = guard::start().is_ok();
        Self {
            is_on,
            user: users::who().user,
            name: String::new(),
            door: None,
            asking: None,
            known: 0,
            waiting: String::new(),
            has_moved: false,
        }
    }
}

/// Words for what can go wrong with a password.
fn words(error: Error) -> &'static str {
    match error {
        Error::WrongPassword => "The password is wrong.",
        Error::TooManyTries => "Too many wrong passwords. Wait a moment.",
        _ => "This did not work.",
    }
}

fn is_down(mouse: &Mouse) -> bool {
    mouse.buttons & 1 != 0
}

impl Desktop {
    /// Starts what was asked for, but not before someone has signed in.
    pub fn begin(&mut self, programs: &str) {
        self.guard.waiting = programs.into();
        if self.guard.is_on && self.guard.user == NOBODY_IN {
            self.open_door();
        } else {
            self.arrive();
        }
    }

    fn arrive(&mut self) {
        let people = door::people();
        let person = people.iter().find(|one| one.number == self.guard.user);
        self.guard.name = person.map_or(String::new(), |person| person.name.clone());
        let waiting = core::mem::take(&mut self.guard.waiting);
        for name in waiting.split(',').filter(|name| !name.is_empty()) {
            let (name, argument) = name.split_once(' ').unwrap_or((name, ""));
            self.start(name, argument);
        }
    }

    fn open_door(&mut self) {
        self.remove_panel();
        self.end_switch(false);
        self.end_drag();
        self.windows_key = None;
        self.told = None;
        self.guard.door = Some(Door::new(self.guard.user, self.look));
        self.scene.panel.is_stale = true;
        self.scene.everything();
    }

    /// Hides everything until the user types the password again.
    pub fn lock(&mut self) {
        if self.guard.door.is_some() {
            return;
        }
        if !self.guard.is_on {
            self.say(None, "only the desktop that starts first can lock".into());
            return;
        }
        self.open_door();
    }

    /// The same, but only for someone who has a password.
    fn lock_if_private(&mut self) {
        let mut people = door::people().into_iter();
        let is_private =
            people.any(|person| person.number == self.guard.user && person.has_password);
        if is_private && self.guard.is_on {
            self.lock();
        }
    }

    /// Locks the screen if nobody has touched anything for a while.
    pub fn lock_if_left(&mut self, now: u64) {
        let after = u64::from(self.choices.lock_after) * 60_000;
        if after > 0 && self.guard.door.is_none() && now >= self.touched + after {
            // Without a password, this looks again after the same time.
            self.touched = now;
            self.lock_if_private();
        }
    }

    /// Ends all programs of the user, and lets someone else sign in.
    pub fn sign_out(&mut self) {
        match guard::sign_out() {
            Ok(()) => {
                self.start_over(NOBODY_IN);
                self.open_door();
            }
            Err(error) => self.say(None, alloc::format!("this did not work: {error}")),
        }
    }

    /// Nothing of one user is for the eyes of the next one.
    fn start_over(&mut self, user: u16) {
        self.guard.user = user;
        self.guard.asking = None;
        self.windows.clear();
        self.ghosts.clear();
        self.copied = None;
        self.messages.clear();
        self.island.dismiss();
        // The kernel has stopped them. Windows from now on are not theirs.
        for started in &mut self.programs {
            started.has_window = true;
        }
        self.windows_changed();
        self.take_choices(Choices::load());
    }

    fn sign_in(&mut self, user: u16, password: &str) {
        match guard::sign_in(user, password) {
            Ok(()) => {
                if user != self.guard.user {
                    self.start_over(user);
                }
                self.guard.door = None;
                self.scene.panel.is_stale = true;
                self.scene.everything();
                self.arrive();
            }
            Err(error) => {
                if let Some(door) = &mut self.guard.door {
                    door.complain(words(error));
                }
                self.damage_door();
            }
        }
    }

    fn damage_door(&mut self) {
        if let Some(door) = &self.guard.door {
            door.damage(&mut self.scene, layer::PANEL);
        }
    }

    fn follow_door(&mut self, order: Option<Order>) {
        let result = match order {
            None => return,
            Some(Order::SignIn(user, password)) => return self.sign_in(user, &password),
            Some(Order::Sleep) => system::rest(),
            Some(Order::Restart) => Err(system::restart()),
            Some(Order::TurnOff) => Err(system::turn_off()),
        };
        if let (Err(error), Some(door)) = (result, &mut self.guard.door) {
            door.complain(words(error));
        }
        self.damage_door();
    }

    /// Goes to sleep, with a locked screen if there is a password.
    pub fn sleep(&mut self) {
        self.lock_if_private();
        self.draw();
        if let Err(error) = system::rest() {
            self.say(None, alloc::format!("this did not work: {error}"));
        }
    }

    /// For the main loop: until the kernel has another question.
    pub fn next_question(&self) -> Wait<'static> {
        if self.guard.is_on {
            guard::other_question(self.guard.known)
        } else {
            Wait::nothing()
        }
    }

    /// Shows the question that is open now, if any.
    pub fn follow_question(&mut self) {
        if !self.guard.is_on {
            return;
        }
        let question = guard::question();
        let id = question.as_ref().map_or(0, |question| question.id);
        if id == self.guard.known {
            return;
        }
        self.guard.known = id;
        self.guard.asking = question.map(|question| Asking::new(&question, is_down(&self.mouse)));
        self.end_drag();
        self.scene.everything();
    }

    fn decide(&mut self, is_yes: Option<bool>) {
        let (Some(is_yes), Some(asking)) = (is_yes, &mut self.guard.asking) else {
            return;
        };
        let password = asking.password();
        if is_yes && asking.needs_password && password.is_empty() {
            return;
        }
        match guard::answer(asking.id, is_yes, &password) {
            Err(error @ (Error::WrongPassword | Error::TooManyTries)) => {
                asking.complain(words(error));
            }
            // It is over, also if the program is gone in the meantime.
            _ => self.guard.asking = None,
        }
        self.damage_question();
    }

    fn damage_question(&mut self) {
        let screen = self.scene.screen();
        self.scene.damage(screen, layer::QUESTION);
    }

    /// Returns whether the key was for the door or the question.
    pub fn press_guarded(&mut self, key: KeyEvent) -> bool {
        if let Some(door) = &mut self.guard.door {
            let order = if key.code == keys::POWER && key.is_pressed {
                Some(Order::Sleep)
            } else {
                door.press(key, self.size)
            };
            self.damage_door();
            self.follow_door(order);
            return true;
        }
        let Some(asking) = &mut self.guard.asking else {
            return false;
        };
        // Someone who lets go of a key that a window has seen is not answering.
        if key.is_pressed {
            let answer = asking.press(key);
            self.damage_question();
            self.decide(answer);
        }
        true
    }

    /// The same for the mouse.
    pub fn point_guarded(&mut self, old: &Mouse) -> bool {
        let new = self.mouse;
        let place = (i32::from(new.x), i32::from(new.y));
        if let Some(door) = &mut self.guard.door {
            let (is_new, order) = door.point(self.size, place, is_down(old), is_down(&new));
            if is_new {
                self.damage_door();
            }
            self.follow_door(order);
            return true;
        }
        let Some(asking) = &mut self.guard.asking else {
            return false;
        };
        let screen = Area::new(0, 0, self.size.0, self.size.1);
        let (is_new, answer) = asking.point(screen, place, new.buttons);
        if is_new {
            self.damage_question();
        }
        self.decide(answer);
        true
    }

    /// Returns whether something still moves.
    pub fn step_guard(&mut self, milliseconds: u32) -> bool {
        if let Some(door) = &mut self.guard.door {
            let moves = door.step(milliseconds);
            if moves || self.guard.has_moved {
                self.damage_door();
            }
            self.guard.has_moved = moves;
            return moves;
        }
        let asking = self.guard.asking.as_mut();
        let moves = asking.is_some_and(|asking| asking.step(milliseconds));
        if moves || self.guard.has_moved {
            self.damage_question();
        }
        self.guard.has_moved = moves;
        moves
    }

    pub fn draw_question(&self, canvas: &mut Canvas) {
        if let (Some(asking), None) = (&self.guard.asking, &self.guard.door) {
            let screen = Area::new(0, 0, self.size.0, self.size.1);
            let ui = Ui {
                look: self.look,
                scheme: self.scheme,
            };
            asking.draw(canvas, &ui, screen);
        }
    }
}
