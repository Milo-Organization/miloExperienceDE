//! The door: where people sign in, and what hides the windows while the screen is
//! locked. This is only how it looks and what is typed. `desktop/guard.rs` asks the
//! kernel whether a password is right.

use crate::controls::Touches;
use crate::scene::Scene;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::color::Look;
use uno::drawing::Area;
use uno::keys;
use uno::motion::Spring;
use uno::screen::KeyEvent;
use uno::text::Style;
use uno::users::{self, NOBODY};
use uno::widgets::{FIELD_HEIGHT, TextField, Ui};

#[path = "door/draw.rs"]
mod draw;

pub use draw::View;

const CARD_WIDTH: i32 = 360;
const CARD_HEIGHT: i32 = 312;
const PADDING: i32 = 28;
/// The radius of the picture of the chosen one.
const PICTURE: i32 = 46;
/// Everyone who can be chosen stands in a row of these.
const CELL_WIDTH: i32 = 104;
const CELL_HEIGHT: i32 = 96;
/// The round buttons in the corner.
const BUTTON: i32 = 44;
/// How far the line to type jumps after a wrong password.
const SHAKE: i32 = 14;

// The numbers of what can be touched.
const ENTER: usize = 0;
const SLEEP: usize = 1;
const RESTART: usize = 2;
const TURN_OFF: usize = 3;
const PEOPLE: usize = 4;

pub struct Person {
    pub number: u16,
    pub name: String,
    pub has_password: bool,
}

/// Everyone who can sign in. Root cannot.
pub fn people() -> Vec<Person> {
    let accounts = users::accounts().filter(|account| account.number != 0);
    accounts
        .map(|account| Person {
            number: account.number as u16,
            name: account.name().to_string(),
            has_password: account.has_password != 0,
        })
        .collect()
}

pub enum Order {
    SignIn(u16, String),
    Sleep,
    Restart,
    TurnOff,
}

pub struct Door {
    people: Vec<Person>,
    chosen: usize,
    /// The first one in the row, if they do not all fit.
    first: usize,
    /// Who is signed in while the screen is locked.
    inside: Option<u16>,
    field: TextField,
    /// Something is wrong, and what.
    problem: Option<String>,
    device: String,
    touches: Touches,
    shake: Spring,
    ui: Ui,
}

impl Door {
    /// `inside` is who has locked the screen, or `NOBODY`.
    pub fn new(inside: u16, look: Look) -> Self {
        let people = people();
        let inside = (u32::from(inside) != NOBODY as u32).then_some(inside);
        let chosen = people.iter().position(|one| Some(one.number) == inside);
        let mut name = [0; uno::abi::MAX_ACCOUNT_NAME];
        Self {
            people,
            chosen: chosen.unwrap_or(0),
            first: 0,
            inside,
            field: TextField::secret(),
            problem: None,
            device: users::device_name(&mut name).to_string(),
            touches: Touches::default(),
            shake: Spring::new(0, 22, 900),
            ui: Ui::new(look),
        }
    }

    pub fn follow(&mut self, look: Look) {
        self.ui.follow(look);
    }

    /// Says what went wrong, and takes the password away.
    pub fn complain(&mut self, problem: &str) {
        self.problem = Some(problem.to_string());
        self.field = TextField::secret();
        self.shake.jump_to(SHAKE);
        self.shake.go_to(0);
    }

    fn person(&self) -> Option<&Person> {
        self.people.get(self.chosen)
    }

    fn has_password(&self) -> bool {
        self.person().is_some_and(|person| person.has_password)
    }

    pub fn card(screen: (i32, i32)) -> Area {
        let free = screen.1 - CARD_HEIGHT;
        Area::new(
            (screen.0 - CARD_WIDTH) / 2,
            (free / 2 + 24).min(free).max(0),
            CARD_WIDTH.min(screen.0),
            CARD_HEIGHT,
        )
    }

    /// The line to type, or the button if there is no password.
    fn field_area(&self, screen: (i32, i32)) -> Area {
        let card = Self::card(screen);
        let top = PADDING + 2 * PICTURE + 12 + Style::TITLE_LARGE.line_height() + 14;
        let width = card.width - 2 * PADDING;
        let (left, width) = match self.has_password() {
            true => (0, width - FIELD_HEIGHT - 8),
            false => (width / 4, width / 2),
        };
        Area::new(card.x + PADDING + left, card.y + top, width, FIELD_HEIGHT)
    }

    /// The button that signs in.
    fn enter_area(&self, screen: (i32, i32)) -> Area {
        let field = self.field_area(screen);
        if self.has_password() {
            Area::new(field.right() + 8, field.y, FIELD_HEIGHT, FIELD_HEIGHT)
        } else {
            field
        }
    }

    fn row(screen: (i32, i32)) -> Area {
        let card = Self::card(screen);
        Area::new(0, card.bottom() + 20, screen.0, CELL_HEIGHT)
    }

    /// How many people fit into the row. One alone needs no choice.
    fn shown(&self, screen: (i32, i32)) -> usize {
        let fit = ((screen.0 - 32) / CELL_WIDTH).max(1) as usize;
        match self.people.len() {
            0 | 1 => 0,
            count => count.min(fit),
        }
    }

    fn cell(&self, screen: (i32, i32), place: usize) -> Option<Area> {
        let shown = self.shown(screen);
        let column = place.checked_sub(self.first).filter(|&at| at < shown)?;
        let row = Self::row(screen);
        let left = (screen.0 - shown as i32 * CELL_WIDTH) / 2;
        Some(Area::new(
            left + column as i32 * CELL_WIDTH,
            row.y,
            CELL_WIDTH,
            CELL_HEIGHT,
        ))
    }

    fn corner(screen: (i32, i32)) -> Area {
        let width = 3 * (BUTTON + 12) + 12;
        let height = BUTTON + 24;
        Area::new(screen.0 - width, screen.1 - height, width, height)
    }

    fn button(screen: (i32, i32), which: usize) -> Area {
        let corner = Self::corner(screen);
        let left = 6 + (which - SLEEP) as i32 * (BUTTON + 12);
        Area::new(corner.x + left, corner.y + 6, BUTTON, BUTTON)
    }

    fn at(&self, screen: (i32, i32), x: i32, y: i32) -> Option<usize> {
        if self.enter_area(screen).contains(x, y) {
            return Some(ENTER);
        }
        let button = (SLEEP..=TURN_OFF).find(|&i| Self::button(screen, i).contains(x, y));
        button.or_else(|| {
            let cells = 0..self.people.len();
            let mut under = cells.filter_map(|place| Some((place, self.cell(screen, place)?)));
            under
                .find(|(_, cell)| cell.contains(x, y))
                .map(|(place, _)| PEOPLE + place)
        })
    }

    fn choose(&mut self, place: usize, screen: (i32, i32)) {
        if place == self.chosen || place >= self.people.len() {
            return;
        }
        self.chosen = place;
        self.problem = None;
        // A password is only for the one that it was typed for.
        self.field = TextField::secret();
        let shown = self.shown(screen).max(1);
        self.first = self.first.min(place).max((place + 1).saturating_sub(shown));
    }

    fn act(&mut self, which: usize, screen: (i32, i32)) -> Option<Order> {
        match which {
            ENTER => {
                let person = self.person()?;
                // Nobody means that as a try.
                if person.has_password && self.field.text().next().is_none() {
                    return None;
                }
                Some(Order::SignIn(person.number, self.field.text().collect()))
            }
            SLEEP => Some(Order::Sleep),
            RESTART => Some(Order::Restart),
            TURN_OFF => Some(Order::TurnOff),
            _ => {
                self.choose(which - PEOPLE, screen);
                None
            }
        }
    }

    pub fn press(&mut self, key: KeyEvent, screen: (i32, i32)) -> Option<Order> {
        if !key.is_pressed {
            return None;
        }
        let last = self.people.len().saturating_sub(1);
        match key.code {
            keys::ENTER => {
                let which = self.touches.focus.unwrap_or(ENTER);
                self.touches.tap(which);
                return self.act(which, screen);
            }
            keys::UP => self.choose(self.chosen.saturating_sub(1), screen),
            keys::DOWN => self.choose((self.chosen + 1).min(last), screen),
            keys::TAB => {
                let is_back = key.held & KeyEvent::SHIFT != 0;
                let focus = self.touches.focus.unwrap_or(ENTER);
                let next = if is_back { focus + TURN_OFF } else { focus + 1 };
                self.touches.focus = Some(next % PEOPLE).filter(|&next| next != ENTER);
            }
            keys::ESCAPE => {
                self.field = TextField::secret();
                self.touches.focus = None;
                self.problem = None;
            }
            _ if self.has_password() => {
                self.touches.focus = None;
                self.field.press(key);
            }
            _ => {}
        }
        None
    }

    /// The pointer moved, or the left button changed.
    pub fn point(
        &mut self,
        screen: (i32, i32),
        (x, y): (i32, i32),
        was_down: bool,
        is_down: bool,
    ) -> (bool, Option<Order>) {
        let at = self.at(screen, x, y);
        let mut is_new = self.touches.point(at);
        let mut order = None;
        if is_down && !was_down {
            self.touches.click(at);
            let field = self.field_area(screen);
            if self.has_password() && field.contains(x, y) {
                self.field.click(field, x);
            }
            is_new = true;
        } else if was_down && !is_down {
            if let Some(which) = self.touches.release(at) {
                order = self.act(which, screen);
            }
            is_new = true;
        }
        (is_new, order)
    }

    /// Returns whether something still moves.
    pub fn step(&mut self, milliseconds: u32) -> bool {
        let count = PEOPLE + self.people.len();
        let chosen = PEOPLE + self.chosen;
        let shakes = self.shake.step(milliseconds);
        let touched = self
            .touches
            .step(milliseconds, count, |which| which == chosen);
        shakes || touched
    }

    /// Everything that changes when someone types or points.
    pub fn damage(&self, scene: &mut Scene, layer: u8) {
        let screen = scene.size;
        scene.damage(Self::card(screen), layer);
        scene.damage(Self::corner(screen), layer);
        if self.shown(screen) > 0 {
            scene.damage(Self::row(screen), layer);
        }
    }
}
