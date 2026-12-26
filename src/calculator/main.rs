//! A calculator that shows the result while someone types.
//!
//!   run calculator
//!   run calculator 2+3*4

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../shared/app.rs"]
mod app;
mod draw;
mod keys;
mod number;
mod sum;
mod symbols;

use alloc::string::String;
use alloc::vec::Vec;
use app::App;
use keys::{KEYS, Key};
use sum::Answer;
use uno::drawing::{Area, Canvas};
use uno::keys as codes;
use uno::motion::Spring;
use uno::screen::KeyEvent;
use uno::widgets::{Hover, Ui};
use uno::windows::{CopiedText, Event, Window};

uno::program!(main);

#[global_allocator]
static HEAP: uno::Heap = uno::Heap::new();

/// Nobody can read longer sums than this.
const LONGEST: usize = 120;
/// How many sums from before there can be.
const PAST: usize = 20;

struct Calculator {
    text: String,
    /// The last result, while the text begins with it.
    answer: Option<Answer>,
    /// The text is only the result, so a digit starts something new.
    is_done: bool,
    problem: Option<&'static str>,
    /// Sums from before, and what came out.
    past: Vec<(String, String)>,
    hover: Hover<usize>,
    /// How far each key is on the way to being held down, up to 256.
    pressed: Vec<Spring>,
    /// The key that the keyboard holds down, and how long it still shows.
    typed: Option<(usize, u32)>,
    size: Area,
}

fn main(argument: &str) {
    if !argument.is_empty() {
        let text: String = argument.chars().filter_map(keys::meaning).collect();
        match sum::result(&text, None) {
            Ok(number) => uno::println!("{}", number.text().replace('−', "-")),
            Err(problem) => {
                uno::println!("{}", problem.text());
                uno::exit(1);
            }
        }
        return;
    }
    let result = Window::new("Calculator", 360, 600).and_then(|window| {
        let mut calculator = Calculator {
            text: String::new(),
            answer: None,
            is_done: false,
            problem: None,
            past: Vec::new(),
            hover: Hover::default(),
            pressed: KEYS.iter().map(|_| Spring::new(0, 60, 900)).collect(),
            typed: None,
            size: window.area(),
        };
        app::run(window, &mut calculator, uno::FOREVER / 2)
    });
    if let Err(error) = result {
        uno::println!("this did not work: {error}");
        uno::exit(1);
    }
}

impl App for Calculator {
    fn draw(&mut self, canvas: &mut Canvas, ui: &Ui) {
        self.size = canvas.area();
        self.draw_all(canvas, ui);
    }

    fn react(&mut self, event: Event, window: &mut Window) -> bool {
        self.size = window.area();
        match event {
            Event::Key(key) if key.is_pressed => self.press(key, window),
            Event::Mouse { x, y, buttons } => {
                let under = self.key_at(x, y);
                let (changed, clicked) = self.hover.update(under, buttons);
                if let Some(place) = clicked {
                    self.do_key(KEYS[place]);
                }
                return changed || clicked.is_some();
            }
            Event::Copied { length, secret } => {
                let mut bytes = [0; LONGEST * 4];
                let Ok(copied) = CopiedText::new(length, secret) else {
                    return false;
                };
                let length = copied.read(&mut bytes);
                let text = String::from_utf8_lossy(&bytes[..length]).into_owned();
                for character in text.chars().filter_map(keys::meaning) {
                    self.add(character);
                }
            }
            Event::Focus(false) => self.hover.clear(),
            _ => return false,
        }
        true
    }

    fn step(&mut self, milliseconds: u32) -> bool {
        self.typed = self
            .typed
            .and_then(|(place, left)| Some((place, left.checked_sub(milliseconds)?)));
        let held = self
            .hover
            .held()
            .filter(|&held| self.hover.over() == Some(held));
        let typed = self.typed.map(|(place, _)| place);
        let mut moves = self.typed.is_some();
        for (place, spring) in self.pressed.iter_mut().enumerate() {
            let is_down = held == Some(place) || typed == Some(place);
            spring.go_to(if is_down { 256 } else { 0 });
            moves |= spring.step(milliseconds);
        }
        moves
    }
}

impl Calculator {
    fn press(&mut self, key: KeyEvent, window: &mut Window) {
        if key.held & KeyEvent::CONTROL != 0 {
            match key.character.to_ascii_lowercase() {
                'c' => {
                    let shown = self.live().unwrap_or_else(|| self.text.clone());
                    let _ = window.copy(&shown);
                }
                'v' => {
                    let _ = window.paste();
                }
                _ => {}
            }
            return;
        }
        let pressed = match key.code {
            codes::ENTER => Some(Key::Result),
            codes::BACKSPACE => Some(Key::Back),
            codes::ESCAPE | codes::DELETE => Some(Key::Clear),
            _ if key.character == '=' => Some(Key::Result),
            _ => None,
        };
        let pressed = pressed.or_else(|| keys::meaning(key.character).map(Key::Text));
        let Some(pressed) = pressed else { return };
        // The key on the screen goes down as well.
        let is_it = |on_screen: &Key| match (*on_screen, pressed) {
            (Key::Brackets, Key::Text('(' | ')')) => true,
            (on_screen, pressed) => on_screen == pressed,
        };
        if let Some(place) = KEYS.iter().position(is_it) {
            self.typed = Some((place, 90));
        }
        self.do_key(pressed);
    }

    fn do_key(&mut self, key: Key) {
        match key {
            Key::Text(character) => self.add(character),
            Key::Brackets => {
                let count = |wanted| self.text.chars().filter(|&c| c == wanted).count();
                let is_open = count('(') > count(')');
                let ends = self.text.chars().last().is_some_and(keys::ends_number);
                self.add(if is_open && ends { ')' } else { '(' });
            }
            Key::Back => {
                self.problem = None;
                // One digit less is another number than the exact answer.
                self.answer = None;
                if core::mem::take(&mut self.is_done) && self.text.contains('e') {
                    self.text.clear();
                }
                self.text.pop();
            }
            Key::Clear => {
                self.text.clear();
                self.answer = None;
                self.is_done = false;
                self.problem = None;
            }
            Key::Result => self.finish(),
        }
    }

    fn add(&mut self, character: char) {
        self.problem = None;
        let is_new = !keys::goes_on(character);
        if core::mem::take(&mut self.is_done) && is_new {
            self.text.clear();
            self.answer = None;
        }
        if self.text.chars().count() >= LONGEST {
            return;
        }
        let last = self.text.chars().last();
        if keys::is_sign(character) && last.is_some_and(keys::is_sign) {
            // The new sign counts instead, but 2×−3 is fine.
            let is_minus = character == '−' && matches!(last, Some('×' | '÷'));
            if !is_minus {
                while self.text.chars().last().is_some_and(keys::is_sign) {
                    self.text.pop();
                }
            }
        }
        // A sum cannot begin with one of these.
        if self.text.is_empty() && keys::goes_on(character) && character != '−' {
            self.text.push('0');
        }
        if character == '.' {
            let is_part = |c: &char| c.is_ascii_digit() || *c == '.';
            let mut number = self.text.chars().rev().take_while(is_part);
            if number.any(|c| c == '.') {
                return;
            }
        }
        self.text.push(character);
    }

    /// What the sum is so far, if it says more than the text.
    fn live(&self) -> Option<String> {
        let is_sum = |c: char| !(c.is_ascii_digit() || c == '.');
        let text = self.text.trim_end_matches(keys::is_sign);
        if self.is_done || !text.trim_start_matches('−').contains(is_sum) {
            return None;
        }
        let number = sum::result(text, self.answer.as_ref()).ok()?;
        Some(number.text())
    }

    fn finish(&mut self) {
        let text = self.text.trim_end_matches(keys::is_sign);
        if self.is_done || text.is_empty() {
            return;
        }
        match sum::result(text, self.answer.as_ref()) {
            Ok(number) => {
                let result = number.text();
                if text != result {
                    self.past.push((text.into(), result.clone()));
                }
                if self.past.len() > PAST {
                    self.past.remove(0);
                }
                self.text = result.clone();
                self.answer = Some(Answer {
                    text: result,
                    number,
                });
                self.is_done = true;
            }
            Err(problem) => self.problem = Some(problem.text()),
        }
    }
}
