//! The notifications: what the desktop and its apps had to say, newest first.

use crate::frames::message::Message;
use crate::panels::apps;
use crate::panels::controls::{self, Touches};
use crate::panels::panel::{Around, Order, Panel};
use alloc::format;
use alloc::string::String;
use uno::drawing::{Area, Canvas, Corners};
use uno::icons::Icon;
use uno::keys;
use uno::motion::Spring;
use uno::screen::KeyEvent;
use uno::text::{self, Style};

const WIDTH: i32 = 380;
const PADDING: i32 = 20;
const INNER: i32 = WIDTH - 2 * PADDING;
const HEADER: i32 = 28;
const GAP: i32 = 14;
const CLEAR_HEIGHT: i32 = 40;
/// A row with one line of text, and the height of a second one.
const ROW: i32 = 64;
const SECOND_LINE: i32 = 18;
/// Where the text of a row starts.
const TEXT_LEFT: i32 = 62;
const TEXT_WIDTH: i32 = INNER - TEXT_LEFT - 16;
const EMPTY_HEIGHT: i32 = 208;
/// The corners of the group of rows, and of the rows inside of it.
const OUTER: i32 = 14;
const BETWEEN: i32 = 4;
/// How far one step of the wheel goes.
const WHEEL: i32 = 40;
/// How many messages are shown at most.
const MOST: usize = 64;
/// The number of the button, after the numbers of the rows.
const CLEAR: usize = MOST;

pub struct Notices {
    touches: Touches,
    /// How far the list is moved up, in pixels.
    scroll: Spring,
}

impl Default for Notices {
    fn default() -> Self {
        Self::new()
    }
}

/// Cuts a text after the last word that fits, and returns both parts.
fn wrap(text: &str, width: i32) -> (&str, &str) {
    let text = text.trim();
    let (first, more) = text.split_once('\n').unwrap_or((text, ""));
    if text::width(Style::BODY, first) <= width {
        return (first, more.trim());
    }
    let mut end = 0;
    for (at, character) in first.char_indices() {
        let next = at + character.len_utf8();
        if text::width(Style::BODY, &first[..next]) > width {
            break;
        }
        end = next;
    }
    // A very long word just gets cut.
    let cut = first[..end].rfind(' ').filter(|&at| at > 0).unwrap_or(end);
    (first[..cut].trim_end(), text[cut..].trim_start())
}

fn row_height(message: &Message) -> i32 {
    let (_, more) = wrap(&message.text, TEXT_WIDTH);
    if more.is_empty() {
        ROW
    } else {
        ROW + SECOND_LINE
    }
}

/// How long ago something came.
fn ago(time: u64, now: u64) -> String {
    let minutes = now.saturating_sub(time) / 60_000;
    match minutes {
        0 => String::from("now"),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    }
}

impl Notices {
    pub fn new() -> Self {
        Self {
            touches: Touches::default(),
            scroll: Spring::new(0, 100, 500),
        }
    }

    /// How high all rows are together.
    fn full(around: &Around) -> i32 {
        let newest = around.messages.iter().rev().take(MOST);
        let heights: i32 = newest.map(|message| row_height(message) + 2).sum();
        (heights - 2).max(0)
    }

    /// The part of the panel that the rows are seen in.
    fn list(&self, around: &Around) -> Area {
        let area = self.area(around);
        let height = area.height - 2 * PADDING - HEADER - 2 * GAP - CLEAR_HEIGHT;
        Area::new(
            area.x + PADDING,
            area.y + PADDING + HEADER + GAP,
            INNER,
            height.max(0),
        )
    }

    fn most_scroll(&self, around: &Around) -> i32 {
        (Self::full(around) - self.list(around).height).max(0)
    }

    /// Every message with its place and where its row is, the newest first with
    /// place 0.
    fn rows<'a>(&self, around: &Around<'a>) -> impl Iterator<Item = (usize, &'a Message, Area)> {
        let list = self.list(around);
        let start = list.y - self.scroll.value();
        let newest = around.messages.iter().rev().take(MOST).enumerate();
        // In one pass, because finding the height of a row takes a while.
        newest.scan(start, move |y, (place, message)| {
            let row = Area::new(list.x, *y, list.width, row_height(message));
            *y += row.height + 2;
            Some((place, message, row))
        })
    }

    fn clear_button(&self, around: &Around) -> Area {
        let area = self.area(around);
        Area::new(
            area.x + PADDING,
            area.bottom() - PADDING - CLEAR_HEIGHT,
            INNER,
            CLEAR_HEIGHT,
        )
    }

    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        if around.messages.is_empty() {
            return None;
        }
        if self.clear_button(around).contains(x, y) {
            return Some(CLEAR);
        }
        if !self.list(around).contains(x, y) {
            return None;
        }
        self.rows(around)
            .find_map(|(place, _, row)| row.contains(x, y).then_some(place))
    }

    fn act(which: usize, around: &Around) -> Option<Order> {
        if which == CLEAR {
            return Some(Order::ClearMessages);
        }
        let message = around.messages.iter().rev().nth(which)?;
        let app = message.app?;
        let window = around.windows.iter().rev().find(|(_, open)| *open == app);
        match window {
            Some(&(id, _)) => Some(Order::Raise(id)),
            None => apps::ALL
                .get(app)
                .map(|app| Order::Start(app.program, app.argument)),
        }
    }

    /// Scrolls so that the row with the focus can be seen.
    fn show(&mut self, around: &Around, place: usize) {
        let list = self.list(around);
        let Some((_, _, row)) = self.rows(around).nth(place) else {
            return;
        };
        let top = row.y + self.scroll.value() - list.y;
        let target = self
            .scroll
            .target()
            .max(top + row.height - list.height)
            .min(top);
        self.scroll.go_to(target.clamp(0, self.most_scroll(around)));
    }

    fn draw_row(
        &self,
        canvas: &mut Canvas,
        around: &Around,
        (place, message, row): (usize, &Message, Area),
    ) {
        let scheme = around.scheme;
        let count = around.messages.len().min(MOST);
        let top = if place == 0 { OUTER } else { BETWEEN };
        let bottom = if place + 1 == count { OUTER } else { BETWEEN };
        let corners = Corners {
            top_left: top,
            top_right: top,
            bottom_left: bottom,
            bottom_right: bottom,
        };
        let feel = self.touches.feel(place, false);
        canvas.round(row, corners, scheme.container_highest, 224);
        controls::light(canvas, row, corners, scheme.on_surface, feel);
        let app = message.app.and_then(|app| apps::ALL.get(app));
        let (fill, ink) = app.map_or(
            (scheme.secondary_container, scheme.on_secondary_container),
            |app| scheme.accent(app.accent),
        );
        let badge = Area::new(row.x + 12, row.y + (row.height - 38) / 2, 38, 38);
        canvas.circle(badge.x + 19, badge.y + 19, 19, fill, 256);
        canvas.icon(
            badge,
            20,
            app.map_or(Icon::INFO, |app| app.icon_filled),
            ink,
        );
        let name = app.map_or("milo", |app| app.name);
        let line = Area::new(
            row.x + TEXT_LEFT,
            row.y + 13,
            TEXT_WIDTH,
            Style::SMALL.line_height(),
        );
        let quiet = scheme.on_surface_quiet;
        let after = canvas.write(line.x, line.y, Style::SMALL, name, quiet);
        let when = format!("  ·  {}", ago(message.time, around.now));
        canvas.write(after, line.y, Style::SMALL, &when, quiet);
        if message.is_new {
            canvas.circle(row.right() - 18, line.y + 8, 4, scheme.primary, 256);
        }
        let (first, more) = wrap(&message.text, TEXT_WIDTH);
        let body = Area::new(line.x, line.bottom() + 3, TEXT_WIDTH, SECOND_LINE);
        canvas.write_left(body, Style::BODY, first, scheme.on_surface);
        if !more.is_empty() {
            let second = body.moved(0, SECOND_LINE);
            let more = more.lines().next().unwrap_or("");
            canvas.write_left(second, Style::BODY, more, scheme.on_surface);
        }
        if self.touches.focus == Some(place) {
            canvas.round_line(row, corners, 2, scheme.primary, 256);
        }
    }
}

impl Panel for Notices {
    fn area(&self, around: &Around) -> Area {
        let top = controls::below_bar();
        let height = if around.messages.is_empty() {
            2 * PADDING + HEADER + 8 + EMPTY_HEIGHT
        } else {
            let frame = 2 * PADDING + HEADER + 2 * GAP + CLEAR_HEIGHT;
            let most = (controls::above_taskbar(around.screen.1) - top).max(frame + ROW);
            (frame + Self::full(around)).min(most)
        };
        // In the middle, below the island.
        Area::new((around.screen.0 - WIDTH) / 2, top, WIDTH, height)
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let scheme = around.scheme;
        let area = self.area(around);
        let header = Area::new(area.x + PADDING + 4, area.y + PADDING, INNER - 8, HEADER);
        canvas.write_left(header, Style::TITLE, "Notifications", scheme.on_surface);
        if around.messages.is_empty() {
            let room = Area::new(area.x + PADDING, header.bottom() + 8, INNER, EMPTY_HEIGHT);
            controls::empty(
                canvas,
                room,
                scheme,
                Icon::BELL,
                "All quiet",
                "Nothing needs you right now",
            );
            return;
        }
        let count = format!("{}", around.messages.len());
        let width = (text::width(Style::LABEL, &count) + 16).max(22);
        let badge = Area::new(header.right() - width, header.y + 3, width, 22);
        canvas.round(badge, 11, scheme.secondary_container, 256);
        canvas.write_in(badge, Style::LABEL, &count, scheme.on_secondary_container);

        let list = self.list(around);
        let clip = canvas.clip;
        canvas.clip = clip.overlap(&list);
        for row in self.rows(around) {
            if !row.2.overlap(&list).is_empty() {
                self.draw_row(canvas, around, row);
            }
        }
        canvas.clip = clip;
        controls::pill_button(
            canvas,
            self.clear_button(around),
            "Clear all",
            (scheme.secondary_container, scheme.on_secondary_container),
            self.touches.feel(CLEAR, false),
            self.touches.focus == Some(CLEAR),
            scheme,
        );
    }

    fn step(&mut self, milliseconds: u32, around: &Around) -> bool {
        let most = self.most_scroll(around);
        if self.scroll.target() > most {
            self.scroll.go_to(most);
        }
        let mut moving = self.scroll.step(milliseconds);
        moving |= self.touches.step(milliseconds, CLEAR + 1, |_| false);
        moving
    }

    fn point(&mut self, x: i32, y: i32, _is_down: bool, around: &Around) -> (bool, Option<Order>) {
        let over = self.at(x, y, around);
        (self.touches.point(over), None)
    }

    fn click(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        self.touches.click(at);
        None
    }

    fn release(&mut self, x: i32, y: i32, around: &Around) -> Option<Order> {
        let at = self.at(x, y, around);
        let which = self.touches.release(at)?;
        Self::act(which, around)
    }

    fn press(&mut self, key: KeyEvent, around: &Around) -> Option<Order> {
        let count = around.messages.len().min(MOST);
        if !key.is_pressed || count == 0 {
            return None;
        }
        self.touches.over = None;
        match key.code {
            keys::UP | keys::DOWN | keys::TAB => {
                let backwards = key.code == keys::UP
                    || (key.code == keys::TAB && key.held & KeyEvent::SHIFT != 0);
                // The rows, and after them the button.
                let place = self.touches.focus.map(|focus| focus.min(count));
                let next = match place {
                    Some(place) if backwards => (place + count) % (count + 1),
                    Some(place) => (place + 1) % (count + 1),
                    None if backwards => count,
                    None => 0,
                };
                if next == count {
                    self.touches.focus = Some(CLEAR);
                } else {
                    self.touches.focus = Some(next);
                    self.show(around, next);
                }
            }
            keys::DELETE => return Some(Order::ClearMessages),
            keys::ENTER => {
                let focus = self.touches.focus?;
                self.touches.tap(focus);
                return Self::act(focus, around);
            }
            _ => {}
        }
        None
    }

    fn wheel(&mut self, lines: i32, around: &Around) -> bool {
        let by = lines.saturating_mul(WHEEL);
        let next = self.scroll.target().saturating_add(by);
        let next = next.clamp(0, self.most_scroll(around));
        let is_new = next != self.scroll.target();
        self.scroll.go_to(next);
        is_new
    }
}
