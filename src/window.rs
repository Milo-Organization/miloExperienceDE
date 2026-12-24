//! A window of another program: what is known about it, and where its parts are.

use alloc::string::String;
use uno::channels::{Channel, SharedMemory};
use uno::drawing::Area;
use uno::windows::{Event, REQUEST_SIZE};

#[path = "window/draw.rs"]
mod draw;
#[path = "window/flight.rs"]
mod flight;

pub use draw::{Chrome, draw};
pub use flight::{Flight, Ghost, snapshot};

/// The height of the header that the desktop draws above the content.
pub const HEADER: i32 = 42;
pub const RADIUS: i32 = 18;
/// How far from the edge of a window the mouse can change its size.
pub const GRIP: i32 = 6;
/// The smallest content that a window can be made by hand.
pub const SMALLEST: (i32, i32) = (220, 60);
/// The places of the three signs in the header.
const BUTTON: i32 = 36;

/// Whether a window fills a fixed part of the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Fit {
    #[default]
    Free,
    Enlarged,
    Left,
    Right,
    /// The whole screen, without a header. The bars get out of the way.
    Full,
}

/// The signs in the header, from the left.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    Hide,
    Enlarge,
    Close,
}

pub const SIGNS: [Sign; 3] = [Sign::Hide, Sign::Enlarge, Sign::Close];

pub struct Window {
    pub id: u64,
    pub channel: Channel,
    /// Not there until the program has sent the first pixels.
    pub memory: Option<SharedMemory>,
    /// Where the pixels are on the screen.
    pub content: Area,
    /// The content before it got to fill a part of the screen.
    pub before: Option<Area>,
    pub fit: Fit,
    /// What it filled before it went to full screen.
    pub before_full: Fit,
    pub is_hidden: bool,
    pub title: String,
    /// The place in `apps::ALL`.
    pub app: usize,
    /// The part of a request that has arrived.
    pub request: [u8; REQUEST_SIZE],
    pub length: usize,
    /// When someone wanted to close it.
    pub closing: Option<u64>,
    /// How it comes into view, if it does right now.
    pub flight: Option<Flight>,
}

impl Window {
    pub fn new(id: u64, channel: Channel, app: usize) -> Self {
        Self {
            id,
            channel,
            memory: None,
            content: Area::default(),
            before: None,
            fit: Fit::Free,
            before_full: Fit::Free,
            is_hidden: false,
            title: String::new(),
            app,
            request: [0; REQUEST_SIZE],
            length: 0,
            closing: None,
            flight: None,
        }
    }

    /// The header and the content together.
    pub fn frame(&self) -> Area {
        Area {
            x: self.content.x,
            y: self.content.y - self.header_height(),
            width: self.content.width,
            height: self.content.height + self.header_height(),
        }
    }

    /// Everything that drawing it can change, with the shadow.
    pub fn reach(&self) -> Area {
        let frame = self.frame();
        let mut reach = shadow_reach(frame);
        if let Some(flight) = &self.flight {
            reach = reach.around(&shadow_reach(flight.area(frame)));
            reach = reach.around(&shadow_reach(flight.from));
        }
        reach
    }

    pub fn header_height(&self) -> i32 {
        if self.fit == Fit::Full { 0 } else { HEADER }
    }

    pub fn header(&self) -> Area {
        Area {
            height: self.header_height(),
            ..self.frame()
        }
    }

    pub fn radius(&self) -> i32 {
        if self.fit == Fit::Free { RADIUS } else { 0 }
    }

    pub fn button(&self, sign: Sign) -> Area {
        let header = self.header();
        let place = match sign {
            Sign::Hide => 3,
            Sign::Enlarge => 2,
            Sign::Close => 1,
        };
        Area::new(
            header.right() - 6 - place * BUTTON,
            header.y + (HEADER - BUTTON) / 2,
            BUTTON,
            BUTTON,
        )
    }

    pub fn sign_at(&self, x: i32, y: i32) -> Option<Sign> {
        SIGNS
            .into_iter()
            .filter(|_| self.fit != Fit::Full)
            .find(|&sign| self.button(sign).contains(x, y))
    }

    pub fn is_visible(&self) -> bool {
        self.memory.is_some() && !self.is_hidden
    }

    /// The program may not read events right now. Waiting for it would stop all
    /// other windows, so it does not get this one then.
    pub fn tell(&self, event: Event) {
        let _ = self.channel.send_now(&event.to_bytes());
    }

    /// The pixels of the content.
    pub fn pixels(&self) -> Option<&[u32]> {
        let memory = self.memory.as_ref()?;
        let count = self.content.width as usize * self.content.height as usize;
        if memory.len() / 4 < count {
            return None;
        }
        // SAFETY: there is enough memory. The program can change it in the
        // meantime, but any number is a valid pixel, and they only get copied.
        Some(unsafe { core::slice::from_raw_parts(memory.as_ptr().cast::<u32>(), count) })
    }
}

/// The room that a frame and its shadow take.
pub fn shadow_reach(frame: Area) -> Area {
    Area::new(
        frame.x - 36,
        frame.y - 28,
        frame.width + 72,
        frame.height + 76,
    )
}
