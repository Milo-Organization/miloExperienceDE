//! The bar of glass along the top edge: the time at the left, the island with
//! notifications and mini widgets in the middle, and battery, network, sound and
//! the info button at the right.

use crate::bars::status::{Network, Status};
use crate::panels::choices::BatteryNumber;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use uno::drawing::Area;
use uno::status_icons::BatteryPill;
use uno::text::{self, Style};

mod draw;
mod island;

pub use draw::{View, draw};
use island::GAP as GAP_BETWEEN;
pub use island::{Island, Widget};

pub const HEIGHT: i32 = 36;
/// The height of the pills on it.
const PILL: i32 = 26;
const EDGE: i32 = 8;
const BATTERY_HEIGHT: i32 = 14;

/// The battery as it shows, if there is one.
pub fn battery_pill(status: &Status, number: BatteryNumber) -> Option<BatteryPill> {
    Some(BatteryPill {
        percent: status.battery?,
        is_charging: status.is_charging,
        shows_number: number == BatteryNumber::Inside,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Time,
    Island,
    /// The keyboard layout.
    Layout,
    Battery,
    Quick,
    Info,
}

pub struct Layout {
    pub time: Area,
    pub island: Area,
    /// Empty if there is only one keyboard layout.
    pub keyboard: Area,
    /// Empty without a battery.
    pub battery: Area,
    pub quick: Area,
    pub info: Area,
}

pub fn time_texts(status: &Status) -> (String, String) {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match status.date {
        Some(date) => {
            let month = MONTHS[usize::from(date.month.clamp(1, 12) - 1)];
            (
                format!("{:02}:{:02}", date.hour, date.minute),
                format!("{} {} {month}", date.weekday_name(), date.day),
            )
        }
        None => ("--:--".into(), String::new()),
    }
}

pub fn time_style() -> Style {
    Style::new(uno::text::Font::Bold, 14)
}

/// The percent next to the battery, if that is chosen.
pub fn battery_text(status: &Status, number: BatteryNumber) -> Option<String> {
    let percent = status.battery?;
    (number == BatteryNumber::Outside).then(|| format!("{percent}%"))
}

pub fn layout(
    screen: (i32, i32),
    status: &Status,
    island: &Island,
    new: usize,
    number: BatteryNumber,
) -> Layout {
    let top = (HEIGHT - PILL) / 2;
    let (time, date) = time_texts(status);
    let width = text::width(time_style(), &time) + 8 + text::width(Style::SMALL, &date) + 24;
    let time = Area::new(EDGE, top, width, PILL);

    let info = Area::new(screen.0 - EDGE - PILL, top, PILL, PILL);
    let quick = Area::new(info.x - 64 - 6, top, 64, PILL);
    let outside =
        battery_text(status, number).map_or(0, |text| text::width(Style::LABEL, &text) + 6);
    let width =
        battery_pill(status, number).map_or(0, |pill| pill.size(BATTERY_HEIGHT).0 + 12 + outside);
    let gap = if width > 0 { 6 } else { 0 };
    let battery = Area::new(quick.x - width - gap, top, width, PILL);

    let width = if status.layout.is_some() { 38 } else { 0 };
    let gap = if width > 0 { 6 } else { 0 };
    let after = if battery.is_empty() { quick } else { battery };
    let keyboard = Area::new(after.x - width - gap, top, width, PILL);

    let width = island.width(status, new);
    let island = Area::new((screen.0 - width) / 2, top, width, PILL);
    Layout {
        time,
        island,
        keyboard,
        battery,
        quick,
        info,
    }
}

impl Layout {
    /// The gaps to the edges of the screen count for the outermost buttons.
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        if !(0..HEIGHT).contains(&y) {
            return None;
        }
        let is_in = |area: Area| !area.is_empty() && (area.x..area.right()).contains(&x);
        if x < self.time.right() {
            Some(Hit::Time)
        } else if x >= self.info.x {
            Some(Hit::Info)
        } else if is_in(self.quick) {
            Some(Hit::Quick)
        } else if is_in(self.battery) {
            Some(Hit::Battery)
        } else if is_in(self.keyboard) {
            Some(Hit::Layout)
        } else if is_in(self.island) {
            Some(Hit::Island)
        } else {
            None
        }
    }

    pub fn area(&self, hit: Hit) -> Area {
        match hit {
            Hit::Time => self.time,
            Hit::Island => self.island,
            Hit::Layout => self.keyboard,
            Hit::Battery => self.battery,
            Hit::Quick => self.quick,
            Hit::Info => self.info,
        }
    }
}

/// The mini widgets that have something to say, from the left.
pub fn widgets(status: &Status) -> Vec<Widget> {
    let mut list = Vec::new();
    list.push(Widget::Bell);
    if status.memory_total > 0 {
        list.push(Widget::Memory);
    }
    if matches!(status.network, Network::Wifi(_)) {
        list.push(Widget::Wifi);
    }
    if status.volume == Some(0) {
        list.push(Widget::Muted);
    }
    list
}
