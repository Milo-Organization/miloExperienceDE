//! The island in the middle: small pills at rest, and one bigger pill with a
//! message or a short event for a while.

use crate::bars::status::{Network, Status};
use alloc::string::String;
use uno::motion::Spring;
use uno::text::{self, Style};

/// How long a message stays.
const STAYS: u64 = 6000;
/// The way to the big pill, for the spring.
const WHOLE: i32 = 4096;
pub const GAP: i32 = 6;
/// A long name of a network gets cut here.
const LONGEST_NAME: i32 = 110;

/// One of the small pills at rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Widget {
    Bell,
    Memory,
    Wifi,
    Muted,
}

impl Widget {
    pub fn width(self, status: &Status, new: usize) -> i32 {
        match self {
            Self::Bell if new > 0 => 50,
            Self::Bell => 34,
            Self::Memory => 34,
            Self::Wifi => match &status.network {
                Network::Wifi(name) => text::width(Style::SMALL, name).min(LONGEST_NAME) + 22,
                _ => 0,
            },
            Self::Muted => 34,
        }
    }
}

/// What the big pill says.
#[derive(Clone, PartialEq, Eq)]
pub struct Note {
    /// The place in `apps::ALL`, if it is about an app.
    pub app: Option<usize>,
    pub text: String,
}

pub struct Island {
    pub note: Option<Note>,
    until: u64,
    /// How much the island has grown, 0..=4096 and a bit more.
    pub spring: Spring,
}

impl Island {
    pub fn new() -> Self {
        Self {
            note: None,
            until: 0,
            spring: Spring::new(0, 75, 420),
        }
    }

    pub fn show(&mut self, app: Option<usize>, text: String, now: u64) {
        self.note = Some(Note { app, text });
        self.until = now + STAYS;
        self.spring.go_to(WHOLE);
    }

    /// Goes back to rest.
    pub fn dismiss(&mut self) {
        self.until = 0;
    }

    pub fn wakes_at(&self) -> Option<u64> {
        (self.note.is_some() && self.until > 0).then_some(self.until)
    }

    /// Returns whether something changed and whether it still moves.
    pub fn step(&mut self, milliseconds: u32, now: u64) -> (bool, bool) {
        if self.note.is_none() {
            return (false, false);
        }
        let mut is_new = false;
        if now >= self.until && self.spring.target() != 0 {
            self.spring.go_to(0);
        }
        if now >= self.until {
            self.until = 0;
        }
        let before = self.spring.value();
        let moves = self.spring.step(milliseconds);
        is_new |= before != self.spring.value();
        if !moves && self.spring.target() == 0 {
            self.note = None;
            is_new = true;
        }
        (is_new, moves)
    }

    /// How wide the small pills are together.
    fn rest_width(status: &Status, new: usize) -> i32 {
        let widgets = super::widgets(status);
        let sum: i32 = widgets.iter().map(|widget| widget.width(status, new)).sum();
        sum + GAP * (widgets.len() as i32 - 1)
    }

    fn note_width(&self) -> i32 {
        let text = self.note.as_ref().map_or("", |note| note.text.as_str());
        (text::width(Style::LABEL, text) + 56).clamp(180, 440)
    }

    pub fn width(&self, status: &Status, new: usize) -> i32 {
        let rest = Self::rest_width(status, new);
        if self.note.is_none() {
            return rest;
        }
        let part = i64::from(self.spring.value().clamp(0, WHOLE + 600));
        let grown = i64::from(self.note_width().max(rest));
        rest + ((grown - i64::from(rest)) * part / i64::from(WHOLE)) as i32
    }

    /// Whether the big pill shows rather than the small ones.
    pub fn is_grown(&self) -> bool {
        self.note.is_some() && self.spring.value() > WHOLE / 4
    }
}
