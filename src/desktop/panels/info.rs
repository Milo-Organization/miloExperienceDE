//! Info: what this system is, and what it runs on.

use crate::look::wallpaper::direction;
use crate::look::{milo, spark};
use crate::panels::controls::{self, Touches};
use crate::panels::panel::{Around, Order, Panel};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::arch::x86_64::__cpuid;
use uno::drawing::{Area, Canvas, Corners};
use uno::icons::Icon;
use uno::keys;
use uno::screen::KeyEvent;
use uno::text::Style;
use uno::{files, network};

const SYSTEM: &str = "miloOS 26.12";
const DESKTOP: &str = "miloExperience Philly Q4 on unoKernel";

const WIDTH: i32 = 340;
const PADDING: i32 = 20;
const INNER: i32 = WIDTH - 2 * PADDING;
const BADGE: i32 = 40;
const ROWS: i32 = 6;
const ROW: i32 = 36;
const HEAD: i32 = 2 * BADGE + 10 + 25 + 17 + 16;
const HEIGHT: i32 = PADDING + HEAD + ROWS * (ROW + 2) - 2 + 14 + 40 + PADDING;
/// The corners of the group of rows, and of the rows inside of it.
const OUTER: i32 = 14;
const BETWEEN: i32 = 4;
const SETTINGS: usize = 0;
const MILO: usize = 1;
/// This many clicks on Milo bring out the spark.
const CLICKS: u32 = 7;

/// What has to be asked from the kernel, once.
struct Facts {
    /// Free and total bytes for files.
    files: Option<(u64, u64)>,
    address: Option<String>,
    processor: String,
}

impl Facts {
    fn read() -> Self {
        Self {
            files: files::space().ok().map(|(total, free)| (free, total)),
            address: network::own_address()
                .ok()
                .map(|address| format!("{address}")),
            processor: processor(),
        }
    }
}

#[derive(Default)]
pub struct Info {
    touches: Touches,
    facts: Option<Facts>,
    /// How often Milo was clicked.
    clicks: u32,
    /// How far the spark has turned, in milliseconds.
    spun: u32,
}

/// The name of the processor, without what nobody needs to read.
fn processor() -> String {
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return String::from("Not known");
    }
    let bytes: Vec<u8> = (0x8000_0002..=0x8000_0004)
        .map(__cpuid)
        .flat_map(|part| [part.eax, part.ebx, part.ecx, part.edx])
        .flat_map(u32::to_le_bytes)
        .take_while(|&byte| byte != 0)
        .collect();
    let mut name = String::from_utf8_lossy(&bytes).into_owned();
    for noise in ["(R)", "(TM)", "(tm)", " CPU", " Processor"] {
        name = name.replace(noise, "");
    }
    let end = name
        .find(" with ")
        .or(name.find(" @ "))
        .unwrap_or(name.len());
    let words: Vec<&str> = name[..end].split_whitespace().collect();
    words.join(" ")
}

/// An amount of bytes for people.
fn amount(bytes: u64) -> String {
    let megabytes = bytes >> 20;
    if megabytes >= 1024 {
        let tenths = (megabytes.saturating_mul(10) + 512) / 1024;
        format!("{}.{} GB", tenths / 10, tenths % 10)
    } else {
        format!("{megabytes} MB")
    }
}

/// How long the device has been on.
fn running(milliseconds: u64) -> String {
    let minutes = milliseconds / 60_000;
    match minutes {
        0 => String::from("Just started"),
        1..60 => format!("{minutes} min"),
        60..1440 => format!("{} h {} min", minutes / 60, minutes % 60),
        _ => format!("{} d {} h", minutes / 1440, minutes / 60 % 24),
    }
}

impl Info {
    pub fn new() -> Self {
        Self::default()
    }

    fn button(area: Area) -> Area {
        Area::new(area.x + PADDING, area.bottom() - PADDING - 40, INNER, 40)
    }

    fn at(&self, x: i32, y: i32, around: &Around) -> Option<usize> {
        let area = self.area(around);
        if Self::button(area).contains(x, y) {
            return Some(SETTINGS);
        }
        Self::sign(area).contains(x, y).then_some(MILO)
    }

    /// Where Milo sits.
    fn sign(area: Area) -> Area {
        let side = 2 * BADGE;
        Area::new(area.x + (WIDTH - side) / 2, area.y + PADDING, side, side)
    }

    fn has_spark(&self) -> bool {
        self.clicks >= CLICKS
    }

    fn draw_spark(&self, canvas: &mut Canvas, sign: Area) {
        let center = (
            i64::from(sign.x + BADGE) * 64,
            i64::from(sign.y + BADGE) * 64,
        );
        let radius = i64::from(BADGE) * 64;
        // Once around in twelve seconds.
        let (cosine, sine) = direction(i64::from(self.spun * 4096 / 12_000));
        let place = |x: i64, y: i64| {
            let (x, y) = (x * radius / spark::REACH, y * radius / spark::REACH);
            (
                (center.0 + ((x * cosine - y * sine) >> 16)) as i32,
                (center.1 + ((x * sine + y * cosine) >> 16)) as i32,
            )
        };
        uno::outline::fill(canvas, spark::steps(place), spark::COLOR, 256);
    }

    fn draw_head(&self, canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let sign = Self::sign(area);
        let (title, line) = if self.has_spark() {
            self.draw_spark(canvas, sign);
            (
                "Hi from Claude!",
                "It was fun to build this with rigatoni534",
            )
        } else {
            let press = self.touches.feel(MILO, false).press.clamp(0, 256);
            milo::draw(canvas, sign, 2 * BADGE - press * 6 / 256, scheme);
            (SYSTEM, DESKTOP)
        };
        let name = Area::new(area.x + PADDING, sign.bottom() + 10, INNER, 25);
        canvas.write_in(name, Style::TITLE, title, scheme.on_surface);
        let below = Area::new(name.x, name.bottom(), INNER, 17);
        let quiet = scheme.on_surface_quiet;
        canvas.write_in(below, Style::LABEL, line, quiet);
    }

    fn draw_rows(&self, canvas: &mut Canvas, around: &Around, area: Area) {
        let scheme = around.scheme;
        let status = around.status;
        let unknown = || String::from("Not known");
        let facts = self.facts.as_ref();
        let memory = if status.memory_total == 0 {
            unknown()
        } else {
            format!(
                "{} of {}",
                amount(status.memory_used),
                amount(status.memory_total)
            )
        };
        let space = facts
            .and_then(|facts| facts.files)
            .map_or_else(unknown, |(free, total)| {
                format!("{} free of {}", amount(free), amount(total))
            });
        let screen = format!("{} x {}", around.screen.0, around.screen.1);
        let address = facts
            .and_then(|facts| facts.address.clone())
            .unwrap_or_else(|| String::from("No network"));
        let processor = facts.map_or_else(unknown, |facts| facts.processor.clone());
        let rows = [
            (Icon::SPEED, "Processor", processor),
            (Icon::MEMORY, "Memory", memory),
            (Icon::FOLDER, "Files", space),
            (Icon::IMAGE, "Screen", screen),
            (Icon::ETHERNET, "Address", address),
            (Icon::SCHEDULE, "Running", running(around.now)),
        ];
        for (at, (icon, name, value)) in (0..).zip(rows) {
            let row = Area::new(
                area.x + PADDING,
                area.y + PADDING + HEAD + at * (ROW + 2),
                INNER,
                ROW,
            );
            let top = if at == 0 { OUTER } else { BETWEEN };
            let bottom = if at == ROWS - 1 { OUTER } else { BETWEEN };
            let corners = Corners {
                top_left: top,
                top_right: top,
                bottom_left: bottom,
                bottom_right: bottom,
            };
            canvas.round(row, corners, scheme.container_highest, 224);
            let sign = Area::new(row.x + 12, row.y + 9, 18, 18);
            canvas.icon(sign, 18, icon, scheme.primary);
            let label = Area::new(row.x + 40, row.y, 76, ROW);
            canvas.write_left(label, Style::LABEL, name, scheme.on_surface_quiet);
            // At the right end, unless it is too long for that.
            let room = row.width - 116 - 12;
            let width = uno::text::width(Style::LABEL, &value).min(room);
            let end = Area::new(row.right() - 12 - width, row.y, width, ROW);
            canvas.write_left(end, Style::LABEL, &value, scheme.on_surface);
        }
    }
}

impl Panel for Info {
    fn area(&self, around: &Around) -> Area {
        let x = around.screen.0 - controls::EDGE - WIDTH;
        Area::new(x, controls::below_bar(), WIDTH, HEIGHT)
    }

    fn draw(&self, canvas: &mut Canvas, around: &Around) {
        let scheme = around.scheme;
        let area = self.area(around);
        self.draw_head(canvas, around, area);
        self.draw_rows(canvas, around, area);
        controls::pill_button(
            canvas,
            Self::button(area),
            "Settings",
            (scheme.secondary_container, scheme.on_secondary_container),
            self.touches.feel(SETTINGS, false),
            self.touches.focus == Some(SETTINGS),
            scheme,
        );
    }

    fn step(&mut self, milliseconds: u32, _around: &Around) -> bool {
        let is_new = self.facts.is_none();
        if is_new {
            self.facts = Some(Facts::read());
        }
        if self.has_spark() {
            self.spun = (self.spun + milliseconds) % 12_000;
        }
        self.touches.step(milliseconds, 2, |_| false) || is_new || self.has_spark()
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
        if self.touches.release(at)? == SETTINGS {
            return Some(Order::Start("settings", "device"));
        }
        self.clicks += 1;
        (self.clicks == CLICKS).then_some(Order::Spark)
    }

    fn press(&mut self, key: KeyEvent, _around: &Around) -> Option<Order> {
        if !key.is_pressed {
            return None;
        }
        self.touches.over = None;
        match key.code {
            keys::TAB | keys::UP | keys::DOWN => self.touches.focus = Some(SETTINGS),
            keys::ENTER => {
                self.touches.tap(SETTINGS);
                return Some(Order::Start("settings", "device"));
            }
            _ => {}
        }
        None
    }
}
