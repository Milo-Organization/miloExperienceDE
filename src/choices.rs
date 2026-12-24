//! What someone has chosen about the desktop, kept in a small text file.
//!
//! The file has lines of `name value`. A line that is missing or damaged just
//! leaves the default, so that a bad file never stops the desktop from starting.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;
use uno::color::Look;
use uno::{files, users};

/// Where the choices are kept, in the folder of the user. The same path at the top is
/// for those who have not chosen anything yet, and for the time before someone signs in.
const PATH: &str = "/settings/desktop.txt";
const FOLDER: &str = "/settings";
/// A longer file than this is not one of ours.
const MOST_BYTES: usize = 4096;
/// More pinned apps than this would not fit on any taskbar.
const MOST_PINNED: usize = 16;
/// Longer names are damage.
const LONGEST_NAME: usize = 32;

/// The colors that someone can pick instead of the one from the wallpaper.
pub const SEEDS: [u32; 10] = [
    0x0067_50A4,
    0x004A_6CF7,
    0x0000_897B,
    0x004C_AF50,
    0x00F9_A825,
    0x00FF_7043,
    0x00E5_3935,
    0x00EC_407A,
    0x008D_6E63,
    0x0060_7D8B,
];

/// What someone can pick for locking the screen, in minutes.
pub const LOCK_AFTER: [u8; 4] = [5, 15, 30, 0];
const DEFAULT_LOCK_AFTER: u8 = 15;

const DEFAULT_WALLPAPER: &str = "aurora";
const DEFAULT_PINNED: [&str; 5] = ["Files", "Web", "Terminal", "Editor", "Settings"];

/// Where the percent of the battery are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatteryNumber {
    /// In the pill.
    #[default]
    Inside,
    /// Next to it.
    Outside,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    /// The name of the wallpaper.
    pub wallpaper: String,
    pub is_dark: bool,
    /// The color that all others come from, or `None` for the one of the
    /// wallpaper.
    pub seed: Option<u32>,
    /// The names of the apps on the taskbar, from the left.
    pub pinned: Vec<String>,
    pub battery_number: BatteryNumber,
    /// After how many minutes without a key or the mouse the screen locks. Zero is
    /// never, and one of `LOCK_AFTER`.
    pub lock_after: u8,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            wallpaper: DEFAULT_WALLPAPER.to_string(),
            is_dark: true,
            seed: None,
            pinned: DEFAULT_PINNED.iter().map(|name| name.to_string()).collect(),
            battery_number: BatteryNumber::Inside,
            lock_after: DEFAULT_LOCK_AFTER,
        }
    }
}

impl Choices {
    /// What the file says, or the defaults if there is none.
    pub fn load() -> Self {
        let mut bytes = [0; MOST_BYTES];
        let own = String::from(users::home().as_str()) + PATH;
        let length = files::read(&own, 0, &mut bytes)
            .or_else(|_| files::read(PATH, 0, &mut bytes))
            .unwrap_or(0);
        let bytes = &bytes[..length.min(MOST_BYTES)];
        Self::parse(&String::from_utf8_lossy(bytes))
    }

    /// Keeps the choices for the next start.
    pub fn save(&self) -> Result<(), uno::Error> {
        // It usually is there already, and then this fails without harm.
        let home = String::from(users::home().as_str());
        let _ = files::make_folder(&(home.clone() + FOLDER));
        files::write(&(home + PATH), self.text().as_bytes())
    }

    /// Reads the lines of a file. Later lines win.
    pub fn parse(text: &str) -> Self {
        let mut choices = Self::default();
        for line in text.lines() {
            let line = line.trim();
            let (name, value) = line.split_once(' ').unwrap_or((line, ""));
            let value = value.trim();
            match name {
                "wallpaper" if is_name(value) => choices.wallpaper = value.to_string(),
                "look" if value == "dark" => choices.is_dark = true,
                "look" if value == "light" => choices.is_dark = false,
                "seed" if value == "wallpaper" => choices.seed = None,
                "seed" if value.len() == 6 => {
                    if let Ok(seed) = u32::from_str_radix(value, 16) {
                        choices.seed = Some(seed);
                    }
                }
                "battery" if value == "inside" => {
                    choices.battery_number = BatteryNumber::Inside;
                }
                "battery" if value == "outside" => {
                    choices.battery_number = BatteryNumber::Outside;
                }
                "lock" => {
                    if let Some(after) = value.parse().ok().filter(|v| LOCK_AFTER.contains(v)) {
                        choices.lock_after = after;
                    }
                }
                // An empty list is a choice too: nothing is pinned.
                "pinned" => {
                    choices.pinned.clear();
                    for app in value.split(',').map(str::trim) {
                        if is_name(app) && !choices.is_pinned(app) {
                            choices.pin(app);
                        }
                    }
                }
                _ => {}
            }
        }
        choices
    }

    /// The lines of the file.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let look = if self.is_dark { "dark" } else { "light" };
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "wallpaper {}", self.wallpaper);
        let _ = writeln!(text, "look {look}");
        match self.seed {
            Some(seed) => {
                let _ = writeln!(text, "seed {:06X}", seed & 0x00FF_FFFF);
            }
            None => text.push_str("seed wallpaper\n"),
        }
        let _ = writeln!(text, "pinned {}", self.pinned.join(","));
        let battery = match self.battery_number {
            BatteryNumber::Inside => "inside",
            BatteryNumber::Outside => "outside",
        };
        let _ = writeln!(text, "battery {battery}");
        let _ = writeln!(text, "lock {}", self.lock_after);
        text
    }

    /// The look for a scheme. `from_wallpaper` is the color that stands out in
    /// the wallpaper, for when none was picked.
    pub fn look(&self, from_wallpaper: u32) -> Look {
        Look {
            seed: self.seed.unwrap_or(from_wallpaper),
            is_dark: self.is_dark,
        }
    }

    pub fn is_pinned(&self, app: &str) -> bool {
        self.pinned
            .iter()
            .any(|name| name.eq_ignore_ascii_case(app))
    }

    /// Puts an app at the end of the taskbar, if it is not there yet and there
    /// is room.
    pub fn pin(&mut self, app: &str) {
        if !self.is_pinned(app) && self.pinned.len() < MOST_PINNED {
            self.pinned.push(app.to_string());
        }
    }
}

/// Whether a text can be the name of a wallpaper or an app.
fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= LONGEST_NAME && !text.chars().any(char::is_control)
}
