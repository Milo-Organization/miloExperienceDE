//! Tells the scripts of a page what the mouse and the keyboard do.

use super::draw;
use super::view::View;
use crate::Browser;
use crate::pages::form::Input;
use crate::pages::tree::Id;
use crate::script::runner::{Given, Task};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::keys;
use uno::screen::KeyEvent;

/// Everything that needs to know where the mouse is.
const MOVES: &[&str] = &[
    "mousemove",
    "mouseover",
    "mouseout",
    "mouseenter",
    "mouseleave",
    "pointermove",
    "pointerover",
    "pointerout",
    "pointerenter",
    "pointerleave",
];
const KEYS: &[&str] = &["keydown", "keypress", "keyup", "beforeinput"];
/// How many keys can wait for a page.
const MOST_KEYS: usize = 32;

/// What the page knows about the mouse.
#[derive(Default)]
pub struct Mouse {
    /// Where the button went down, while it is held.
    down: Option<Id>,
    is_over: bool,
}

/// The keys that are held, the way that scripts count them.
fn held(held: u8) -> i32 {
    let pairs = [
        (KeyEvent::CONTROL, 1),
        (KeyEvent::SHIFT, 2),
        (KeyEvent::ALT, 4),
        (KeyEvent::WINDOWS, 8),
    ];
    let held = pairs.iter().filter(|(key, _)| held & key != 0);
    held.map(|(_, number)| number).sum()
}

/// Names of a key: what it types or does, which one it is, and its old number.
fn names(key: KeyEvent) -> (String, String, i32) {
    let (name, code, number) = match key.code {
        keys::ESCAPE => ("Escape", "Escape", 27),
        keys::BACKSPACE => ("Backspace", "Backspace", 8),
        keys::TAB => ("Tab", "Tab", 9),
        keys::ENTER => ("Enter", "Enter", 13),
        keys::ALT => ("Alt", "AltLeft", 18),
        keys::RIGHT_ALT => ("Alt", "AltRight", 18),
        0x1D => ("Control", "ControlLeft", 17),
        0x11D => ("Control", "ControlRight", 17),
        0x2A => ("Shift", "ShiftLeft", 16),
        0x36 => ("Shift", "ShiftRight", 16),
        0x3A => ("CapsLock", "CapsLock", 20),
        keys::LEFT_WINDOWS => ("Meta", "MetaLeft", 91),
        keys::RIGHT_WINDOWS => ("Meta", "MetaRight", 92),
        keys::HOME => ("Home", "Home", 36),
        keys::END => ("End", "End", 35),
        keys::UP => ("ArrowUp", "ArrowUp", 38),
        keys::DOWN => ("ArrowDown", "ArrowDown", 40),
        keys::LEFT => ("ArrowLeft", "ArrowLeft", 37),
        keys::RIGHT => ("ArrowRight", "ArrowRight", 39),
        keys::PAGE_UP => ("PageUp", "PageUp", 33),
        keys::PAGE_DOWN => ("PageDown", "PageDown", 34),
        keys::DELETE => ("Delete", "Delete", 46),
        0x3B..=0x44 => {
            let number = i32::from(key.code) - 0x3A;
            let name = alloc::format!("F{number}");
            return (name.clone(), name, 111 + number);
        }
        code => {
            let (row, first) = match code {
                0x02..=0x0B => ("1234567890", 0x02),
                0x10..=0x19 => ("QWERTYUIOP", 0x10),
                0x1E..=0x26 => ("ASDFGHJKL", 0x1E),
                0x2C..=0x32 => ("ZXCVBNM", 0x2C),
                _ => ("", 0),
            };
            let printed = row.as_bytes().get(usize::from(code.wrapping_sub(first)));
            let (code, number) = match (printed, code) {
                (Some(digit @ b'0'..=b'9'), _) => {
                    (alloc::format!("Digit{}", *digit as char), i32::from(*digit))
                }
                (Some(letter), _) => {
                    // The number is about the letter, and not about the key.
                    let typed = key.character.to_ascii_uppercase();
                    let number = if typed.is_ascii_uppercase() {
                        typed as i32
                    } else {
                        i32::from(*letter)
                    };
                    (alloc::format!("Key{}", *letter as char), number)
                }
                (None, 0x39) => ("Space".into(), 32),
                (None, 0x0C) => ("Minus".into(), 189),
                (None, 0x0D) => ("Equal".into(), 187),
                (None, 0x1A) => ("BracketLeft".into(), 219),
                (None, 0x1B) => ("BracketRight".into(), 221),
                (None, 0x27) => ("Semicolon".into(), 186),
                (None, 0x28) => ("Quote".into(), 222),
                (None, 0x29) => ("Backquote".into(), 192),
                (None, 0x2B) => ("Backslash".into(), 220),
                (None, 0x33) => ("Comma".into(), 188),
                (None, 0x34) => ("Period".into(), 190),
                (None, 0x35) => ("Slash".into(), 191),
                _ => (String::new(), 0),
            };
            let name = match key.character {
                c if c.is_control() => "Unidentified".to_string(),
                c => c.to_string(),
            };
            return (name, code, number);
        }
    };
    (name.to_string(), code.to_string(), number)
}

impl View {
    /// The element at a place in the window.
    fn element_at(&self, x: i32, y: i32) -> Option<Id> {
        let tree = &self.document.as_ref()?.tree;
        let node = self.list.node_at(x, y, self.scroll)?;
        tree.around_shown(node)
            .find(|&id| tree.element(id).is_some())
    }

    /// The first element that two others are both in.
    fn common(&self, one: Id, other: Id) -> Option<Id> {
        let tree = &self.document.as_ref()?.tree;
        tree.around_shown(one)
            .find(|&id| tree.around_shown(other).any(|around| around == id))
    }

    /// What is in the text field that has the focus.
    fn typed_text(&mut self) -> Option<Vec<char>> {
        self.typing().map(|typed| typed.text.clone())
    }
}

impl Browser {
    pub fn has_scripts(&self) -> bool {
        let view = self.tabs[self.now].view.as_ref();
        view.is_some_and(|view| view.scripts.is_some())
    }

    /// The mouse did something. `is_page` says whether it is on the page now.
    pub fn tell_mouse(&mut self, pressed: u8, released: u8, is_page: bool) {
        let (x, y) = (self.pointer.0, self.pointer.1 - draw::TOP);
        let (buttons, held) = (self.buttons, held(self.held));
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        if view.scripts.is_none() {
            return;
        }
        let node = view.element_at(x, y).filter(|_| is_page);
        let about = |button: i32| {
            let numbers = [x, y, button, i32::from(buttons), held];
            numbers.map(Given::Number).into()
        };
        let mouse = &mut self.mouse;
        if view.hears(MOVES) {
            if is_page || mouse.down.is_some() {
                view.tell(Task::Event("move", node, about(0)));
            } else if mouse.is_over {
                view.tell(Task::event("out", None));
            }
        }
        mouse.is_over = is_page;
        // The numbers of the buttons are in another order for scripts.
        let names = [(1, 0), (2, 2), (4, 1)];
        for (button, name) in names {
            if pressed & button != 0 && is_page {
                if button == 1 {
                    mouse.down = node;
                }
                view.tell(Task::Event("down", node, about(name)));
            }
            if released & button == 0 || (button != 1 && !is_page) {
                continue;
            }
            let down = if button == 1 { mouse.down.take() } else { None };
            if button == 1 && down.is_none() {
                continue;
            }
            view.tell(Task::Event("up", node, about(name)));
            if let Some((down, up)) = down.zip(node)
                && let Some(clicked) = view.common(down, up)
            {
                view.tell(Task::Event("click", Some(clicked), about(name)));
            }
        }
    }

    pub fn tell_wheel(&mut self, distance: i32) {
        let (x, y) = (self.pointer.0, self.pointer.1 - draw::TOP);
        if let Some(view) = &mut self.tabs[self.now].view
            && view.hears(&["wheel", "mousewheel"])
        {
            let node = view.element_at(x, y);
            let given = [x, y, distance].map(Given::Number).into();
            view.tell(Task::Event("wheel", node, given));
        }
    }

    /// A key for the page. Its scripts can want it first.
    pub fn press_for_page(&mut self, key: KeyEvent, is_repeated: bool) {
        let number = self.next_key;
        let Some(view) = &mut self.tabs[self.now].view else {
            return self.press_usual(key);
        };
        view.has_acted = true;
        // Buttons and links that have the focus are up to the scripts, too.
        let is_text = view.typing().is_some();
        let is_other = view.scripts.is_some() && view.focus.is_some() && !is_text;
        if !is_other && !view.hears(KEYS) {
            return self.press_usual(key);
        }
        self.next_key += 1;
        if self.keys.len() >= MOST_KEYS {
            self.keys.pop_front();
        }
        self.keys.push_back((number, key));
        let (name, code, old) = names(key);
        let given = Vec::from([
            Given::Number(number as i32),
            Given::Text(name),
            Given::Text(code),
            Given::Number(old),
            Given::Number(held(key.held)),
            Given::Number(is_repeated.into()),
        ]);
        view.tell(Task::Event("key", view.focus, given));
    }

    pub fn release_for_page(&mut self, key: KeyEvent) {
        if let Some(view) = &mut self.tabs[self.now].view
            && view.hears(&["keyup"])
        {
            let (name, code, old) = names(key);
            let given = Vec::from([
                Given::Text(name),
                Given::Text(code),
                Given::Number(old),
                Given::Number(held(key.held)),
                Given::Number(0),
            ]);
            view.tell(Task::Event("keyup", view.focus, given));
        }
    }

    /// What a key does if no script has another idea.
    pub fn press_usual(&mut self, key: KeyEvent) {
        if self.press_for_sound(key) {
            return;
        }
        let has_control = key.held & KeyEvent::CONTROL != 0 && key.held & KeyEvent::ALT == 0;
        if has_control && (self.press_for_marks(key) || !self.is_for_text(key)) {
            return;
        }
        let view = self.tabs[self.now].view.as_mut();
        let Some(view) = view.filter(|view| view.scripts.is_some()) else {
            if !self.press_in_form(key) {
                self.press_in_page(key);
            }
            return;
        };
        let focus = view.focus;
        if key.code == keys::ENTER && view.typing().is_some_and(|typed| !typed.has_lines) {
            return view.tell(Task::event("enter", focus));
        }
        let before = view.typed_text();
        if !self.press_in_form(key) {
            self.press_in_page(key);
        }
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        if view.focus != focus {
            let given = Vec::from([Given::Node(focus)]);
            view.tell(Task::Event("focus", view.focus, given));
            return;
        }
        let after = view.typed_text();
        if let Some(node) = focus.filter(|_| before != after) {
            let grew = after.map_or(0, |text| text.len()) >= before.map_or(0, |text| text.len());
            let character = key.character;
            let text = if grew && !character.is_control() {
                character.to_string()
            } else {
                String::new()
            };
            self.tell_typed(node, &text);
        }
    }

    /// Someone chose something in a list of the page.
    pub fn tell_chosen(&mut self, node: Id) {
        if let Some(view) = &mut self.tabs[self.now].view
            && matches!(view.inputs.0.get(&node), Some(Input::Chosen(_)))
        {
            view.tell(Task::event("chosen", Some(node)));
        }
    }
}
