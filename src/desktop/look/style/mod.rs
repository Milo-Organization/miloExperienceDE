//! "Wallpaper and style": the picture behind everything, the color that all
//! others come from, dark or light, and how the battery shows its number.
//! What is picked counts at once.

use crate::look::wallpaper::{Wallpaper, seed_of};
use crate::panels::choices::{BatteryNumber, Choices, SEEDS};
use crate::panels::controls::{self, Paint, Touches};
use crate::panels::panel::{Around, Order, Panel};
use crate::picture::Picture;
use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::keys;
use uno::screen::KeyEvent;
use uno::sync::Mutex;
use uno::text::Style as Letters;

mod draw;

const WIDTH: i32 = 600;
const PADDING: i32 = 24;
const INNER: i32 = WIDTH - 2 * PADDING;
const COLUMNS: usize = 4;
const THUMB_WIDTH: i32 = 129;
const THUMB_HEIGHT: i32 = 81;
const THUMB_GAP: i32 = (INNER - COLUMNS as i32 * THUMB_WIDTH) / (COLUMNS as i32 - 1);
const THUMB_RADIUS: i32 = 14;
/// A thumbnail with its name and the space to the next row.
const ROW: i32 = THUMB_HEIGHT + 6 + 15 + 12;
const DOT: i32 = 36;
/// Time for the panel to arrive before the photos get read, which takes a
/// moment each.
const WAIT: u32 = 300;

const PICTURES: usize = Wallpaper::ALL.len();
const ROWS: i32 = PICTURES.div_ceil(COLUMNS) as i32;
/// The title, the pictures, the colors and the pills, with the space between.
const HEIGHT: i32 = 2 * PADDING + 35 + 16 + ROWS * ROW + 26 + DOT + 16 + 17 + 8 + 40;
/// "From the wallpaper" and the other colors.
const DOTS: usize = 1 + SEEDS.len();
const FIRST_DOT: usize = PICTURES;
const DARK: usize = FIRST_DOT + DOTS;
const LIGHT: usize = DARK + 1;
const INSIDE: usize = LIGHT + 1;
const OUTSIDE: usize = INSIDE + 1;
const CLOSE: usize = OUTSIDE + 1;
const COUNT: usize = CLOSE + 1;

/// The number that the small batteries show.
const PREVIEW: u8 = 72;

/// What takes long to make. It stays while the panel is closed, so that it is
/// only made once.
struct Kept {
    /// Small wallpapers, made one after the other.
    thumbs: Vec<Option<Picture>>,
    /// The scheme that the drawn wallpapers were made with.
    scheme: Option<Scheme>,
    /// The color of the chosen wallpaper, and which one it was.
    from_wallpaper: Option<(Wallpaper, u32)>,
}

const NOTHING_KEPT: Kept = Kept {
    thumbs: Vec::new(),
    scheme: None,
    from_wallpaper: None,
};

static KEPT: Mutex<Kept> = Mutex::new(NOTHING_KEPT);

pub struct Style {
    touches: Touches,
    kept: Kept,
    waited: u32,
}

impl Drop for Style {
    fn drop(&mut self) {
        *KEPT.lock() = core::mem::replace(&mut self.kept, NOTHING_KEPT);
    }
}

impl Default for Style {
    fn default() -> Self {
        Self::new()
    }
}

/// What a number stands for, if picking it changes something.
fn picked(which: usize, choices: &Choices) -> Option<Choices> {
    let mut next = choices.clone();
    match which {
        0..PICTURES => next.wallpaper = Wallpaper::ALL[which].short_name().into(),
        FIRST_DOT => next.seed = None,
        DARK => next.is_dark = true,
        LIGHT => next.is_dark = false,
        INSIDE => next.battery_number = BatteryNumber::Inside,
        OUTSIDE => next.battery_number = BatteryNumber::Outside,
        _ => next.seed = Some(*SEEDS.get(which.checked_sub(FIRST_DOT + 1)?)?),
    }
    Some(next).filter(|next| next != choices)
}

fn is_on(which: usize, choices: &Choices) -> bool {
    which != CLOSE && which < COUNT && picked(which, choices).is_none()
}

impl Style {
    pub fn new() -> Self {
        Self {
            touches: Touches::default(),
            kept: core::mem::replace(&mut KEPT.lock(), NOTHING_KEPT),
            waited: 0,
        }
    }

    fn spot(area: Area, which: usize) -> Area {
        let left = area.x + PADDING;
        let thumbs = area.y + PADDING + Letters::TITLE_LARGE.line_height() + 16;
        let dots = thumbs + ROWS * ROW + 26;
        let pills = dots + DOT + 16 + Letters::LABEL.line_height() + 8;
        match which {
            0..PICTURES => Area::new(
                left + (which % COLUMNS) as i32 * (THUMB_WIDTH + THUMB_GAP),
                thumbs + (which / COLUMNS) as i32 * ROW,
                THUMB_WIDTH,
                THUMB_HEIGHT,
            ),
            FIRST_DOT..DARK => {
                let at = (which - FIRST_DOT) as i32;
                let step = (INNER - DOT) * at / (DOTS as i32 - 1);
                Area::new(left + step, dots, DOT, DOT)
            }
            DARK => Area::new(left, pills, 103, 40),
            LIGHT => Area::new(left + 105, pills, 103, 40),
            INSIDE => Area::new(area.right() - PADDING - 248, pills, 110, 40),
            OUTSIDE => Area::new(area.right() - PADDING - 136, pills, 136, 40),
            _ => Area::new(area.right() - PADDING - 36, area.y + PADDING, 36, 36),
        }
    }

    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        let area = self.area(around);
        (0..COUNT).find(|&which| {
            let mut spot = Self::spot(area, which);
            // The name below a picture belongs to it.
            if which < PICTURES {
                spot.height += 21;
            }
            spot.contains(x, y)
        })
    }

    fn act(which: usize, around: &Around) -> Option<Order> {
        if which == CLOSE {
            return Some(Order::Close);
        }
        picked(which, around.choices).map(Order::Choose)
    }

    /// Makes the next small wallpaper that is missing.
    fn make_thumb(&mut self, scheme: &Scheme) {
        let Some(at) = self.kept.thumbs.iter().position(Option::is_none) else {
            return;
        };
        let (width, height) = (THUMB_WIDTH as u32, THUMB_HEIGHT as u32);
        // One that cannot be made stays an empty picture, and is not tried again.
        let picture = Wallpaper::ALL[at]
            .picture(width, height, scheme, 0)
            .unwrap_or_default();
        self.kept.thumbs[at] = Some(picture);
    }

    /// Finds the color of the chosen wallpaper, once its small picture is there.
    fn find_color(&mut self, choices: &Choices) -> bool {
        let Some(wallpaper) = Wallpaper::from_short_name(&choices.wallpaper) else {
            return false;
        };
        // The drawn one has no color of its own.
        if wallpaper.file().is_none()
            || self
                .kept
                .from_wallpaper
                .is_some_and(|(of, _)| of == wallpaper)
        {
            return false;
        }
        let at = Wallpaper::ALL.iter().position(|&one| one == wallpaper);
        let picture = at.and_then(|at| self.kept.thumbs.get(at)?.as_ref());
        let Some(picture) = picture.filter(|picture| !picture.pixels.is_empty()) else {
            return false;
        };
        self.kept.from_wallpaper = Some((wallpaper, seed_of(picture)));
        true
    }

    fn move_focus(&mut self, code: u16) {
        let Some(at) = self.touches.focus else {
            self.touches.focus = Some(0);
            return;
        };
        let next = match code {
            keys::LEFT => at.saturating_sub(1),
            keys::RIGHT => (at + 1).min(COUNT - 1),
            keys::UP => match at {
                0..COLUMNS => CLOSE,
                COLUMNS..PICTURES => at - COLUMNS,
                FIRST_DOT..DARK => PICTURES - COLUMNS,
                DARK..CLOSE => FIRST_DOT,
                _ => CLOSE,
            },
            _ => match at {
                0..PICTURES if at + COLUMNS < PICTURES => at + COLUMNS,
                0..PICTURES => FIRST_DOT,
                FIRST_DOT..DARK => DARK,
                CLOSE => 0,
                _ => at,
            },
        };
        self.touches.focus = Some(next);
    }
}

impl Panel for Style {
    fn area(&self, around: &Around) -> Area {
        // In the middle of what the two bars leave free.
        let top = controls::below_bar();
        let room = controls::above_taskbar(around.screen.1) - top;
        Area::new(
            (around.screen.0 - WIDTH) / 2,
            top + ((room - HEIGHT) / 2).max(0),
            WIDTH,
            HEIGHT,
        )
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let scheme = around.scheme;
        let area = self.area(around);
        let title = Area::new(
            area.x + PADDING,
            area.y + PADDING,
            INNER - 48,
            Letters::TITLE_LARGE.line_height(),
        );
        let words = "Wallpaper and style";
        canvas.write_left(title, Letters::TITLE_LARGE, words, scheme.on_surface);
        controls::round_button(
            canvas,
            Self::spot(area, CLOSE),
            (Icon::CLOSE, Icon::CLOSE),
            Paint::tonal(scheme),
            self.touches.feel(CLOSE, false),
            self.touches.focus == Some(CLOSE),
            scheme,
        );
        for which in 0..PICTURES {
            self.draw_thumb(canvas, around, area, which);
        }
        let quiet = scheme.on_surface_quiet;
        let heading = |canvas: &mut Canvas, above: usize, words: &str| {
            let spot = Self::spot(area, above);
            let height = Letters::LABEL.line_height();
            let label = Area::new(spot.x, spot.y - height - 8, 260, height);
            canvas.write_left(label, Letters::LABEL, words, quiet);
        };
        let color_name = match around.choices.seed {
            None => "Color from the wallpaper",
            Some(_) => "Color",
        };
        heading(canvas, FIRST_DOT, color_name);
        heading(canvas, DARK, "Mode");
        heading(canvas, INSIDE, "Battery number");
        for which in FIRST_DOT..DARK {
            self.draw_dot(canvas, around, area, which);
        }
        for which in DARK..CLOSE {
            self.draw_pill(canvas, around, area, which);
        }
    }

    fn step(&mut self, milliseconds: u32, around: &Around) -> bool {
        let mut moving = self
            .touches
            .step(milliseconds, COUNT, |which| is_on(which, around.choices));
        if self.kept.thumbs.len() != PICTURES {
            self.kept.thumbs.resize_with(PICTURES, || None);
        }
        // The drawn wallpaper has the colors of the scheme.
        if self.kept.scheme != Some(*around.scheme) {
            self.kept.scheme = Some(*around.scheme);
            for (thumb, wallpaper) in self.kept.thumbs.iter_mut().zip(Wallpaper::ALL) {
                if wallpaper.file().is_none() {
                    *thumb = None;
                }
            }
        }
        if self.kept.thumbs.iter().any(Option::is_none) {
            self.waited = self.waited.saturating_add(milliseconds);
            // One in a step, so that other things happen in between.
            if self.waited >= WAIT {
                self.make_thumb(around.scheme);
            }
            moving = true;
        }
        moving |= self.find_color(around.choices);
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
        if !key.is_pressed {
            return None;
        }
        self.touches.over = None;
        match key.code {
            keys::LEFT | keys::RIGHT | keys::UP | keys::DOWN => self.move_focus(key.code),
            keys::TAB => {
                let by = if key.held & KeyEvent::SHIFT != 0 {
                    -1
                } else {
                    1
                };
                self.touches.walk(by, COUNT);
            }
            _ if key.code == keys::ENTER || key.character == ' ' => {
                let focus = self.touches.focus?;
                self.touches.tap(focus);
                return Self::act(focus, around);
            }
            _ => {}
        }
        None
    }
}
