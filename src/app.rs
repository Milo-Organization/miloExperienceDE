//! What the small apps have in common: a window that gets drawn when something
//! changes, and many times in a second while something moves.

use alloc::vec;
use alloc::vec::Vec;
use uno::Error;
use uno::drawing::{Area, Canvas};
use uno::widgets::Ui;
use uno::windows::{Event, Window};

/// How long a frame lasts while something moves, in milliseconds.
const FRAME: u64 = 16;

/// What happens in the window of an app. Whatever returns a `bool` says whether the
/// window has to be drawn again.
pub trait App {
    /// Draws all of the window.
    fn draw(&mut self, canvas: &mut Canvas, ui: &Ui);

    /// A key, the mouse, or anything else that is not about the window itself.
    fn react(&mut self, event: Event, window: &mut Window) -> bool;

    /// Looks for news, as often as `run` was told.
    fn refresh(&mut self) -> bool {
        false
    }

    /// Lets some milliseconds pass. While this is true, it gets called again soon.
    fn step(&mut self, _milliseconds: u32) -> bool {
        false
    }
}

/// Runs an app until someone closes the window. `every` is the time between two
/// calls of `refresh`, in milliseconds.
pub fn run(mut window: Window, app: &mut impl App, every: u64) -> Result<(), Error> {
    let mut ui = Ui::default();
    // What gets drawn goes here first, so that the window never shows half of it.
    let mut back: Vec<u32> = Vec::new();
    let mut refreshed = uno::uptime();
    let mut last = refreshed;
    let mut moves = false;
    let mut is_dirty = true;
    app.refresh();
    loop {
        if is_dirty {
            draw(&mut window, app, &ui, &mut back)?;
            is_dirty = false;
        }
        let now = uno::uptime();
        let wait = if moves {
            // Drawing is a part of the frame.
            (last + FRAME).saturating_sub(now)
        } else {
            (refreshed + every).saturating_sub(now)
        };
        let mut next = window.next_event(wait);
        loop {
            match next {
                Ok(Event::Close) => return Ok(()),
                Ok(Event::Resize { width, height }) => {
                    window.resize(width, height)?;
                    is_dirty = true;
                }
                Ok(Event::Look(look)) => is_dirty |= ui.follow(look),
                Ok(event) => is_dirty |= app.react(event, &mut window),
                Err(Error::TimedOut) => break,
                Err(error) => return Err(error),
            }
            next = window.next_event(0);
        }
        let now = uno::uptime();
        if now >= refreshed + every {
            is_dirty |= app.refresh();
            refreshed = now;
        }
        // Events can come sooner than the next frame.
        if moves && now < last + FRAME {
            continue;
        }
        // After resting, the first frame should not jump far.
        let passed = if moves { (now - last).min(100) } else { FRAME };
        last = now;
        let still = app.step(passed as u32);
        is_dirty |= still || moves;
        moves = still;
    }
}

fn draw(
    window: &mut Window,
    app: &mut impl App,
    ui: &Ui,
    back: &mut Vec<u32>,
) -> Result<(), Error> {
    let (width, height) = (window.width() as u32, window.height() as u32);
    let count = width as usize * height as usize;
    if back.len() != count {
        *back = vec![0; count];
    }
    app.draw(&mut Canvas::new(back, width, height), ui);
    let area = Area::new(0, 0, width as i32, height as i32);
    window.canvas().copy(area, back, width as usize);
    window.show_all()
}
