//! The controls of something that plays: a button, the time, and how loud it is.

use crate::sound::player::Condition;
use crate::video::movie::ENDLESS;
use alloc::format;
use alloc::string::String;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};

/// How large they are if the page does not say so.
pub const SIZE: (i32, i32) = (300, 40);
/// How wide they have to be for the time, for the button that makes it quiet, and for
/// the line next to that.
const WITH_TIME: i32 = 180;
const WITH_BUTTON: i32 = 110;
const WITH_VOLUME: i32 = 380;
const VOLUME: i32 = 64;
const LINE: i32 = 4;

/// How far the controls of a film are from its edges.
const EDGE: i32 = 10;

/// Where the controls are on a film.
pub fn on_film(film: Area) -> Area {
    let edge = if film.width > 200 && film.height > 100 {
        EDGE
    } else {
        0
    };
    let height = film.height.min(SIZE.1);
    let y = film.bottom() - height - edge;
    Area::new(film.x + edge, y, film.width - 2 * edge, height)
}

/// What the mouse can be on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Play,
    Line,
    Quiet,
    Volume,
}

/// Where everything is.
pub struct Controls {
    area: Area,
    time: Option<Area>,
    line: Area,
    quiet: Option<Area>,
    volume: Option<Area>,
}

/// Like "3:05", or "1:02:09" if it is that long.
fn clock(time: u64) -> String {
    let seconds = time / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl Controls {
    pub fn new(area: Area, condition: &Condition) -> Self {
        let button = area.height.min(48);
        let part = |x: i32, width: i32| Area::new(x, area.y, width, area.height);
        let (mut left, mut right) = (area.x + button, area.right() - 14);
        let volume = (area.width >= WITH_VOLUME).then(|| {
            right -= VOLUME;
            part(right, VOLUME)
        });
        let quiet = (area.width >= WITH_BUTTON).then(|| {
            right -= if volume.is_some() { 34 } else { 26 };
            part(right, 30)
        });
        let time = (area.width >= WITH_TIME).then(|| {
            // It is as wide as it ever gets, so that the line stays where it is.
            let longest = Self::text(condition.time, condition.time.unwrap_or(0));
            let longest = longest.replace(|c: char| c.is_ascii_digit(), "0");
            let wide = text::width(Style::SMALL, &longest) + 4;
            left += wide + 14;
            part(left - wide - 14, wide)
        });
        let end = if quiet.is_some() { right - 10 } else { right };
        Self {
            area,
            time,
            line: part(left, (end - left).max(0)),
            quiet,
            volume,
        }
    }

    fn text(time: Option<u64>, place: u64) -> String {
        match time {
            Some(time) if time < ENDLESS => format!("{} / {}", clock(place), clock(time)),
            _ => clock(place),
        }
    }

    pub fn part_at(&self, x: i32, y: i32) -> Option<Part> {
        let is_in = |area: Option<Area>, more: i32| {
            area.is_some_and(|a| x >= a.x - more && x < a.right() + more)
        };
        if !self.area.contains(x, y) {
            None
        } else if is_in(self.volume, 4) {
            Some(Part::Volume)
        } else if is_in(self.quiet, 0) {
            Some(Part::Quiet)
        } else if is_in(Some(self.line), 4) {
            Some(Part::Line)
        } else {
            Some(Part::Play)
        }
    }

    /// How far a place is along a line, of 1000.
    pub fn along(&self, part: Part, x: i32) -> u32 {
        let line = match part {
            Part::Volume => self.volume.unwrap_or(self.line),
            _ => self.line,
        };
        let along = (x - line.x).clamp(0, line.width.max(1));
        (along * 1000 / line.width.max(1)) as u32
    }

    /// `volume` is of 1000, and `accent` is the color of what is on.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        condition: &Condition,
        volume: u32,
        is_dark: bool,
        accent: u32,
    ) {
        let (back, front) = if is_dark {
            (0x2B2D31, 0xE8EAED)
        } else {
            (0xF1F3F4, 0x202124)
        };
        let area = self.area;
        canvas.round(area, area.height.min(48) / 2, back, 256);
        let button = area.height.min(48);
        let button = Area::new(area.x, area.y, button, area.height);
        let mark = button.inside((button.width.min(button.height) - 16).max(0) / 2);
        if condition.has_failed {
            canvas.icon(button, 18, Icon::MUSIC_NOTE, front);
            let room = Area::new(button.right(), area.y, area.right() - button.right() - 8, 0);
            let height = Style::SMALL.line_height();
            let y = area.y + (area.height - height) / 2;
            let room = Area { y, height, ..room };
            canvas.write_left(room, Style::SMALL, "This cannot play here", front);
            return;
        }
        if condition.is_playing {
            for x in [mark.x + 2, mark.right() - 7] {
                canvas.round(Area::new(x, mark.y + 1, 5, mark.height - 2), 1, front, 256);
            }
        } else {
            triangle(
                canvas,
                Area::new(mark.x + 3, mark.y, 13, mark.height),
                front,
            );
        }
        if let Some(time) = self.time {
            let shown = Self::text(condition.time, condition.place);
            let height = Style::SMALL.line_height();
            let y = time.y + (time.height - height) / 2;
            canvas.write_left(Area { y, height, ..time }, Style::SMALL, &shown, front);
        }
        let time = condition.time.unwrap_or(0).max(1);
        let share = |place: u64| (place.min(time) * 1000 / time) as i32;
        line(canvas, self.line, share(condition.loaded), front, 60);
        line(canvas, self.line, share(condition.place), accent, 256);
        if condition.time.is_some() {
            knob(canvas, self.line, share(condition.place), accent);
        }
        if let Some(quiet) = self.quiet {
            let icon = match volume {
                0 => Icon::VOLUME_OFF,
                1..500 => Icon::VOLUME_DOWN,
                _ => Icon::VOLUME_UP,
            };
            canvas.icon(quiet, 18, icon, front);
        }
        if let Some(place) = self.volume {
            line(canvas, place, volume as i32, front, 256);
            knob(canvas, place, volume as i32, front);
        }
    }
}

/// A line that is full up to a share of 1000. What is left of it is fainter.
fn line(canvas: &mut Canvas, area: Area, share: i32, color: u32, alpha: u32) {
    let y = area.y + (area.height - LINE) / 2;
    let whole = Area::new(area.x, y, area.width, LINE);
    if whole.is_empty() {
        return;
    }
    canvas.round(whole, LINE / 2, color, 32);
    let full = Area {
        width: whole.width * share / 1000,
        ..whole
    };
    if full.width > 0 {
        canvas.round(full, LINE / 2, color, alpha);
    }
}

fn knob(canvas: &mut Canvas, area: Area, share: i32, color: u32) {
    let x = area.x + area.width * share / 1000;
    let place = Area::new(x - 6, area.y + area.height / 2 - 6, 12, 12);
    canvas.round(place, 6, color, 256);
}

/// One that points to the right.
fn triangle(canvas: &mut Canvas, area: Area, color: u32) {
    for row in 0..area.height {
        // How wide it is there, in parts of 256.
        let from_middle = (2 * row + 1 - area.height).abs();
        let wide = area.width * 256 * (area.height - from_middle) / area.height;
        let (whole, rest) = (wide / 256, wide % 256);
        let y = area.y + row;
        canvas.fill(Area::new(area.x, y, whole, 1), color);
        canvas.shade(Area::new(area.x + whole, y, 1, 1), color, rest as u32);
    }
}
