//! Text in a field, while someone types and marks parts of it.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::Range;
use uno::keys;
use uno::screen::KeyEvent;

/// The most characters that someone can type into a field.
pub const MOST: usize = 20_000;

/// Text that someone changes.
#[derive(Clone, Default)]
pub struct Typed {
    pub text: Vec<char>,
    /// The character that the next one goes before.
    pub cursor: usize,
    /// Everything between here and the cursor is marked.
    pub start: usize,
    /// How far the text has moved to the left and up, so that the cursor is seen.
    pub moved: Cell<(i32, i32)>,
    pub is_secret: bool,
    pub has_lines: bool,
}

fn is_in_word(c: &char) -> bool {
    c.is_alphanumeric() || *c == '_'
}

impl Typed {
    pub fn new(text: &str, is_secret: bool, has_lines: bool) -> Self {
        let text: Vec<char> = text.chars().collect();
        Self {
            cursor: text.len(),
            start: text.len(),
            text,
            moved: Cell::default(),
            is_secret,
            has_lines,
        }
    }

    pub fn clear(&mut self) {
        self.text = Vec::new();
        self.go_to(0);
    }

    pub fn marked(&self) -> Range<usize> {
        self.start.min(self.cursor)..self.start.max(self.cursor)
    }

    /// What is marked, to copy it. Nobody gets to copy a password.
    pub fn chosen(&self) -> String {
        if self.is_secret {
            return String::new();
        }
        self.text[self.marked()].iter().collect()
    }

    /// Puts the cursor somewhere, with nothing marked.
    pub fn go_to(&mut self, place: usize) {
        self.mark(place, place);
    }

    /// Marks everything from one place to another, where the cursor goes.
    pub fn mark(&mut self, start: usize, cursor: usize) {
        self.start = start.min(self.text.len());
        self.cursor = cursor.min(self.text.len());
    }

    pub fn mark_all(&mut self) {
        self.mark(0, self.text.len());
    }

    /// Marks the word at the cursor, or the letter after it.
    pub fn mark_word(&mut self) {
        // Nobody has to know where the words in a password are.
        if self.is_secret {
            return self.mark_all();
        }
        let (before, after) = self.text.split_at(self.cursor);
        let start = before.iter().rposition(|c| !is_in_word(c));
        let start = start.map_or(0, |place| place + 1);
        let count = after.iter().take_while(|c| is_in_word(c)).count();
        let end = self.cursor + count;
        if start == end {
            self.mark(start, end + 1);
        } else {
            self.mark(start, end);
        }
    }

    pub fn mark_line(&mut self) {
        let end = self.line_end();
        self.mark(self.line_start(), end);
    }

    /// Takes out what is marked.
    pub fn remove_marked(&mut self) {
        let marked = self.marked();
        self.text.drain(marked.clone());
        self.go_to(marked.start);
    }

    /// Puts a character in the place of what is marked.
    pub fn insert(&mut self, character: char) {
        let is_fine = !character.is_control() || (character == '\n' && self.has_lines);
        if !is_fine {
            return;
        }
        self.remove_marked();
        if self.text.len() < MOST {
            self.text.insert(self.cursor, character);
            self.go_to(self.cursor + 1);
        }
    }

    pub fn press(&mut self, key: KeyEvent) {
        if key.held & KeyEvent::ALT != 0 {
            return;
        }
        let has_control = key.held & KeyEvent::CONTROL != 0;
        let has_shift = key.held & KeyEvent::SHIFT != 0;
        let marked = self.marked();
        let leaves_marks = !marked.is_empty() && !has_shift && !has_control;
        let cursor = match key.code {
            keys::LEFT if leaves_marks => marked.start,
            keys::RIGHT if leaves_marks => marked.end,
            keys::LEFT => self.before(has_control),
            keys::RIGHT => self.after(has_control),
            keys::HOME if has_control => 0,
            keys::END if has_control => self.text.len(),
            keys::HOME => self.line_start(),
            keys::END => self.line_end(),
            keys::UP => self.above(),
            keys::DOWN => self.below(),
            keys::ENTER => return self.insert('\n'),
            keys::DELETE | keys::BACKSPACE => {
                if marked.is_empty() {
                    self.start = if key.code == keys::DELETE {
                        self.after(has_control)
                    } else {
                        self.before(has_control)
                    };
                }
                return self.remove_marked();
            }
            _ if has_control => return,
            _ => return self.insert(key.character),
        };
        let start = if has_shift { self.start } else { cursor };
        self.mark(start, cursor);
    }

    /// One letter or one word to the front.
    fn before(&self, is_word: bool) -> usize {
        if !is_word || self.is_secret {
            return if is_word {
                0
            } else {
                self.cursor.saturating_sub(1)
            };
        }
        let before = &self.text[..self.cursor];
        let end = before.iter().rposition(is_in_word);
        let start = before[..end.unwrap_or(0)]
            .iter()
            .rposition(|c| !is_in_word(c));
        start.map_or(0, |place| place + 1)
    }

    /// One letter or one word to the end.
    fn after(&self, is_word: bool) -> usize {
        let count = self.text.len();
        if !is_word || self.is_secret {
            return if is_word {
                count
            } else {
                (self.cursor + 1).min(count)
            };
        }
        let mut after = (self.cursor..count).skip_while(|&place| is_in_word(&self.text[place]));
        after
            .find(|&place| is_in_word(&self.text[place]))
            .unwrap_or(count)
    }

    fn above(&self) -> usize {
        let start = self.line_start();
        let Some(end) = start.checked_sub(1) else {
            return 0;
        };
        (self.start_of(end) + self.cursor - start).min(end)
    }

    fn below(&self) -> usize {
        let end = self.line_end();
        if end == self.text.len() {
            return end;
        }
        let along = self.cursor - self.line_start();
        (end + 1 + along).min(self.end_of(end + 1))
    }

    fn line_start(&self) -> usize {
        self.start_of(self.cursor)
    }

    fn line_end(&self) -> usize {
        self.end_of(self.cursor)
    }

    /// The start of the line that a place is in.
    fn start_of(&self, place: usize) -> usize {
        let before = self.text[..place].iter().rposition(|c| *c == '\n');
        before.map_or(0, |at| at + 1)
    }

    fn end_of(&self, place: usize) -> usize {
        let after = self.text[place..].iter().position(|c| *c == '\n');
        after.map_or(self.text.len(), |at| place + at)
    }
}
