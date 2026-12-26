//! What the floating panels of glass have in common.

use crate::bars::status::Status;
use crate::frames::message::Message;
use crate::panels::choices::Choices;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::screen::KeyEvent;

/// How round the corners of panels are.
pub const PANEL_RADIUS: i32 = 24;

/// What panels can look at.
pub struct Around<'a> {
    pub scheme: &'a Scheme,
    pub screen: (i32, i32),
    pub pointer: (i32, i32),
    /// Uptime in milliseconds.
    pub now: u64,
    /// Battery, network, volume, date and memory, all read already.
    pub status: &'a Status,
    pub choices: &'a Choices,
    /// The newest is last.
    pub messages: &'a [Message],
    /// The number and the place in `apps::ALL` of every open window.
    pub windows: &'a [(u64, usize)],
    /// Who has signed in.
    pub user: &'a str,
    /// The button that opened the panel.
    pub anchor: Area,
}

/// What a panel wants the desktop to do.
pub enum Order {
    /// A program and its argument.
    Start(&'static str, &'static str),
    Close,
    Open(Kind),
    Raise(u64),
    SetVolume(u8),
    /// Turns Tailscale on or off.
    Tailscale(bool),
    Choose(Choices),
    ClearMessages,
    /// Lets the spark join the shapes on the wallpaper.
    Spark,
    TurnOff,
    Sleep,
    Restart,
    /// Hides everything until the user signs in again.
    Lock,
    SignOut,
    /// Closes the desktop.
    Leave,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Launcher,
    Quick,
    Notices,
    Style,
    Month,
    Power,
    Info,
}

/// A floating pane of glass. The desktop draws the glass, moves it in and out, and
/// closes it for a click outside or Escape.
pub trait Panel {
    /// Where it is on the screen when it is open.
    fn area(&self, around: &Around) -> Area;
    /// What is on the glass. `canvas.clip` is set, and coordinates are those of
    /// the screen.
    fn draw(&self, canvas: &mut Canvas, around: &Around);
    /// Moves things, and says whether something still moves.
    fn step(&mut self, milliseconds: u32, around: &Around) -> bool;
    /// The pointer moved. `is_down` means that the left button is held since a
    /// click in here. Returns whether to draw again, and orders.
    fn point(&mut self, x: i32, y: i32, is_down: bool, around: &Around) -> (bool, Option<Order>);
    /// The button went down.
    fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order>;
    /// And up again: buttons act here, if the pointer is still on them.
    fn release(&mut self, x: i32, y: i32, around: &Around) -> Option<Order>;
    fn press(&mut self, key: KeyEvent, around: &Around) -> Option<Order>;
    fn wheel(&mut self, _lines: i32, _around: &Around) -> bool {
        false
    }
}
