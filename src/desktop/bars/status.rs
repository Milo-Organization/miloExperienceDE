//! What the status line and the panels show about the device.

use alloc::string::String;
use alloc::vec;
use uno::calendar::Date;
use uno::{Error, network, sound, system, tailscale};

/// How the device is connected.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Network {
    /// With the name of the network.
    Wifi(String),
    Cable,
    #[default]
    None,
}

/// The connection to the devices in a Tailscale network.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tailscale {
    /// Nobody has ever turned it on.
    #[default]
    Unused,
    Off,
    Connecting,
    SignIn,
    /// With the number of other devices that are there.
    On(usize),
}

impl Tailscale {
    /// Returns nothing if the program is too busy to answer.
    fn read() -> Option<Self> {
        // The desktop must not wait for long.
        const PATIENCE: u64 = 100;

        let mut buffer = vec![0; tailscale::MAX_ANSWER];
        let status = match tailscale::ask("status", &mut buffer, PATIENCE) {
            Err(Error::NotFound) => return Some(Self::Unused),
            status => status.ok()?,
        };
        Some(match tailscale::field(status, "state") {
            "on" => {
                let devices = tailscale::devices(status);
                Self::On(devices.filter(|device| device.is_online).count())
            }
            "sign-in" => Self::SignIn,
            "connecting" => Self::Connecting,
            _ => Self::Off,
        })
    }
}

/// Everything already read, so that drawing does not ask the kernel.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Status {
    /// How full the battery is, from 0 to 100, if there is one.
    pub battery: Option<u8>,
    pub is_charging: bool,
    /// Until the battery is empty, or full while charging. Zero if not known.
    pub minutes: u32,
    pub network: Network,
    pub tailscale: Tailscale,
    /// How strong the Wi-Fi signal is, in dBm, so less than zero.
    pub signal: i32,
    /// From 0 to 100, if there is sound.
    pub volume: Option<u8>,
    /// The short name of the keyboard layout, such as "DE", if someone switches
    /// between more than one.
    pub layout: Option<String>,
    pub date: Option<Date>,
    /// In bytes.
    pub memory_used: u64,
    pub memory_total: u64,
}

fn read_layout() -> Option<String> {
    let is_several = system::chosen_layouts().is_ok_and(|chosen| chosen.is_several);
    let name = system::short_layout_name(system::layout().ok()?).filter(|_| is_several)?;
    // Two letters are enough to tell them apart.
    let name = name.as_str().chars().take(2);
    Some(name.flat_map(char::to_uppercase).collect())
}

impl Status {
    /// Some things stay like `before` if there is no answer in time.
    pub fn read(before: Option<&Self>) -> Self {
        let power = system::power();
        let has_battery = power.is(system::PowerInfo::HAS_BATTERY);
        let mut signal = 0;
        let network = match system::wifi::current() {
            Ok(wifi) if wifi.state == system::WifiInfo::CONNECTED => {
                // In steps, so that it does not change all the time.
                signal = wifi.signal / 5 * 5;
                Network::Wifi(String::from_utf8_lossy(wifi.name_bytes()).into_owned())
            }
            _ if network::own_address().is_ok() => Network::Cable,
            _ => Network::None,
        };
        let (total, free) = uno::memory();
        let mut date = uno::time().ok().map(Date::from_seconds);
        // Only the minute is shown, so seconds do not count as a change.
        if let Some(date) = &mut date {
            date.second = 0;
        }
        Self {
            battery: has_battery.then(|| power.percent.min(100) as u8),
            is_charging: has_battery && power.is(system::PowerInfo::CHARGING),
            minutes: if has_battery { power.minutes } else { 0 },
            network,
            tailscale: Tailscale::read()
                .or(before.map(|before| before.tailscale))
                .unwrap_or_default(),
            signal,
            volume: sound::volume().ok(),
            layout: read_layout(),
            date,
            // In steps of a megabyte, so that it does not change all the time.
            memory_used: total.saturating_sub(free) >> 20 << 20,
            memory_total: total,
        }
    }
}
