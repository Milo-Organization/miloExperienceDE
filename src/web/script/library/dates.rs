//! "Date". The device does not know its time zone, so its own time counts as the
//! time of the world.

use crate::script::run::objects::{Call, Kind};
use crate::script::run::values::{Fallible, Value};
use crate::script::run::{Basic, Engine};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const DAY: i64 = 86_400_000;
/// The last time that a date can have.
const FARTHEST: f64 = 8.64e15;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// The time when the engine started, which later ones count from.
#[derive(Clone, Copy)]
pub struct Clock {
    /// Milliseconds since 1970.
    start: i64,
    /// Milliseconds since the device started.
    uptime: u64,
}

pub fn clock() -> Clock {
    Clock {
        start: uno::time().unwrap_or(0) as i64 * 1000,
        uptime: uno::uptime(),
    }
}

impl Clock {
    pub fn now(&self) -> f64 {
        (self.start + self.since() as i64) as f64
    }

    /// Milliseconds since the engine started.
    pub fn since(&self) -> u64 {
        uno::uptime().saturating_sub(self.uptime)
    }
}

/// Year, month from 0, day, hour, minute, second, millisecond and weekday.
type Parts = [i64; 8];

fn parts(time: f64) -> Parts {
    let time = time as i64;
    let (days, rest) = (time.div_euclid(DAY), time.rem_euclid(DAY));
    // Counting years from March puts the leap day at the end of each. The calendar
    // repeats after 400 years, which have 146097 days.
    let shifted = days + 719_468;
    let (era, day) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (year * 365 + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let is_next_year = month >= 10;
    [
        era * 400 + year + i64::from(is_next_year),
        if is_next_year { month - 10 } else { month + 2 },
        day - (153 * month + 2) / 5 + 1,
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000,
        (days + 4).rem_euclid(7),
    ]
}

/// The time for parts, which can be more than fits, such as the 40th of May.
fn time_of(parts: &[f64]) -> f64 {
    if parts
        .iter()
        .any(|part| !part.is_finite() || part.abs() > 1e16)
    {
        return f64::NAN;
    }
    let get = |at: usize, otherwise| parts.get(at).map_or(otherwise, |&part| part as i64);
    let (year, month) = (get(0, 1970), get(1, 0));
    if year.abs() > 400_000 || month.abs() > 5_000_000 {
        return f64::NAN;
    }
    let (year, month) = (year + month.div_euclid(12), month.rem_euclid(12));
    let (year, month) = if month < 2 {
        (year - 1, month + 10)
    } else {
        (year, month - 2)
    };
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    let days = days + (153 * month + 2) / 5 - 719_468;
    let time = (days as f64 + (get(2, 1) - 1) as f64) * DAY as f64
        + get(3, 0) as f64 * 3_600_000.0
        + get(4, 0) as f64 * 60_000.0
        + get(5, 0) as f64 * 1000.0
        + get(6, 0) as f64;
    limited(time)
}

fn limited(time: f64) -> f64 {
    if time.is_nan() || time.abs() > FARTHEST {
        return f64::NAN;
    }
    super::math::trunc(time) + 0.0
}

/// Reads "2026-12-24T10:00:00Z".
fn read_standard(text: &str) -> Option<f64> {
    let (date, time) = match text.split_once(['T', 't', ' ']) {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let (sign, date) = match date.as_bytes().first()? {
        b'-' => (-1.0, &date[1..]),
        b'+' => (1.0, &date[1..]),
        _ => (1.0, date),
    };
    let mut numbers = Vec::new();
    for part in date.split('-') {
        if part.len() < 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        numbers.push(part.parse::<f64>().ok()?);
    }
    if numbers.len() > 3 || date.split('-').next()?.len() < 4 {
        return None;
    }
    numbers[0] *= sign;
    if numbers.len() > 1 {
        numbers[1] -= 1.0;
    }
    if numbers
        .get(1)
        .is_some_and(|month| !(0.0..12.0).contains(month))
        || numbers.get(2).is_some_and(|day| !(1.0..32.0).contains(day))
    {
        return Some(f64::NAN);
    }
    let start = time_of(&numbers);
    match time {
        Some(time) => Some(start + read_time(time)?),
        None => Some(start),
    }
}

/// Reads "10:00:00.123+01:00" into milliseconds.
fn read_time(text: &str) -> Option<f64> {
    let text = text.trim();
    let end = text.find(['Z', 'z', '+', '-']).unwrap_or(text.len());
    let (clock, zone) = text.split_at(end);
    let mut clock = clock.trim().split(':');
    let hour: f64 = clock.next()?.parse().ok()?;
    let minute: f64 = clock.next()?.parse().ok()?;
    let second: f64 = match clock.next() {
        Some(second) => second.replace(',', ".").parse().ok()?,
        None => 0.0,
    };
    if hour > 24.0 || minute > 59.0 || second >= 61.0 {
        return Some(f64::NAN);
    }
    let time = (hour * 60.0 + minute) * 60_000.0 + super::math::trunc(second * 1000.0 + 0.001);
    Some(time - read_zone(zone)?)
}

fn read_zone(zone: &str) -> Option<f64> {
    let Some(rest) = zone.strip_prefix(['+', '-']) else {
        return Some(0.0);
    };
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    let number: f64 = digits.parse().ok()?;
    let minutes = if digits.len() > 2 {
        super::math::trunc(number / 100.0) * 60.0 + number % 100.0
    } else {
        number * 60.0
    };
    let sign = if zone.starts_with('-') { -1.0 } else { 1.0 };
    Some(minutes * 60_000.0 * sign)
}

/// Reads what people write, such as "Dec 24, 2026 10:00 PM" and "24 Dec 2026".
fn read_loose(text: &str) -> Option<f64> {
    let text = text.split('(').next()?;
    let (mut month, mut numbers, mut time, mut zone) = (None, Vec::new(), 0.0, 0.0);
    let mut year = None;
    let words = text.split([' ', ',', '\t']).filter(|word| !word.is_empty());
    for word in words {
        let lower = word.to_ascii_lowercase();
        if word.contains(':') {
            time = read_time(word)?;
        } else if matches!(lower.as_str(), "pm" | "am") {
            let hour = time / 3_600_000.0;
            if lower == "pm" && hour < 12.0 {
                time += 12.0 * 3_600_000.0;
            } else if lower == "am" && hour >= 12.0 {
                time -= 12.0 * 3_600_000.0;
            }
        } else if matches!(lower.as_str(), "gmt" | "utc" | "z" | "at" | "of") {
        } else if let Some(shift) = lower.strip_prefix("gmt").or(lower.strip_prefix("utc")) {
            zone = read_zone(shift)?;
        } else if lower.starts_with(['+', '-']) && !numbers.is_empty() && word.len() > 4 {
            zone = read_zone(word)?;
        } else if let Some(found) = name_in(&MONTHS, &lower) {
            month = Some(found);
        } else if name_in(&DAYS, &lower).is_some() {
        } else if word.contains(['/', '-', '.']) {
            for part in word.split(['/', '-', '.']) {
                match name_in(&MONTHS, &part.to_ascii_lowercase()) {
                    Some(found) => month = Some(found),
                    None => numbers.push(part.parse::<f64>().ok()?),
                }
            }
        } else {
            let digits = lower.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            let number: f64 = digits.parse().ok()?;
            if digits.len() >= 4 {
                year = Some(number);
            } else {
                numbers.push(number);
            }
        }
    }
    if year.is_none() {
        let at = numbers.iter().position(|&number| number > 31.0);
        year = match at {
            Some(at) => Some(numbers.remove(at)),
            None if numbers.len() > usize::from(month.is_none()) + 1 => numbers.pop(),
            None => None,
        };
    }
    let mut numbers = numbers.into_iter();
    let month = match month {
        Some(month) => month as f64,
        None => numbers.next()? - 1.0,
    };
    let day = numbers.next().unwrap_or(1.0);
    let mut year = year?;
    if year < 50.0 {
        year += 2000.0;
    } else if year < 100.0 {
        year += 1900.0;
    }
    if !(0.0..12.0).contains(&month) || !(1.0..32.0).contains(&day) {
        return None;
    }
    Some(time_of(&[year, month, day]) + time - zone)
}

fn name_in(names: &[&str], word: &str) -> Option<usize> {
    let start = word.get(..3)?;
    names
        .iter()
        .position(|name| name.eq_ignore_ascii_case(start))
}

pub fn read(text: &str) -> f64 {
    let text = text.trim();
    let time = read_standard(text).or_else(|| read_loose(text));
    limited(time.unwrap_or(f64::NAN))
}

fn standard_text(time: f64) -> String {
    let [year, month, day, hour, minute, second, rest, _] = parts(time);
    let month = month + 1;
    let year = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{year:+07}")
    };
    format!("{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{rest:03}Z")
}

impl Engine {
    pub(super) fn install_dates(&mut self) {
        let prototype = self.basic(Basic::Date);
        let class = self.class("Date", 7, new, Basic::Date);
        self.methods(
            class,
            &[("now", 0, now), ("parse", 1, parse), ("UTC", 7, utc)],
        );
        for (at, name) in [
            "FullYear",
            "Month",
            "Date",
            "Hours",
            "Minutes",
            "Seconds",
            "Milliseconds",
            "Day",
        ]
        .into_iter()
        .enumerate()
        {
            let get: super::NativeFunction = [
                get::<0>, get::<1>, get::<2>, get::<3>, get::<4>, get::<5>, get::<6>, get::<7>,
            ][at];
            let set: super::NativeFunction = [
                set::<0>, set::<1>, set::<2>, set::<3>, set::<4>, set::<5>, set::<6>, set::<6>,
            ][at];
            for zone in ["", "UTC"] {
                self.methods(prototype, &[(&format!("get{zone}{name}"), 0, get)]);
                if at < 7 {
                    self.methods(prototype, &[(&format!("set{zone}{name}"), 1, set)]);
                }
            }
        }
        self.methods(
            prototype,
            &[
                ("getTime", 0, own_time),
                ("getTimezoneOffset", 0, zone),
                ("getYear", 0, short_year),
                ("setTime", 1, set_time),
                ("toDateString", 0, date_text),
                ("toISOString", 0, to_standard),
                ("toJSON", 1, to_json),
                ("toString", 0, long_text),
                ("toTimeString", 0, time_text),
                ("toUTCString", 0, world_text),
                ("toGMTString", 0, world_text),
                ("valueOf", 0, own_time),
            ],
        );
    }

    fn this_time(&mut self, call: Call) -> Fallible<f64> {
        match self.kind(call.this) {
            Kind::Date(time) => Ok(*time),
            _ => self.type_error("this is not a Date object."),
        }
    }

    fn given_parts(&mut self, call: Call) -> Fallible<Vec<f64>> {
        let mut parts = Vec::new();
        for at in 0..call.count.min(7) {
            let part = self.to_number(call.get(self, at))?;
            parts.push(super::math::trunc(part));
        }
        // Years of two digits are from the last century.
        if let Some(year) = parts.first_mut()
            && (0.0..100.0).contains(year)
        {
            *year += 1900.0;
        }
        Ok(parts)
    }
}

fn new(engine: &mut Engine, call: Call) -> Fallible {
    if !call.is_new() {
        let time = engine.clock.now();
        return Ok(engine.text(&long(time)));
    }
    let time = match call.count {
        0 => engine.clock.now(),
        1 => {
            let value = call.get(engine, 0);
            if let Kind::Date(time) = *engine.kind(value) {
                time
            } else {
                match engine.to_primitive(value, crate::script::run::convert::Wish::None)? {
                    text @ Value::Text(_) => read(&engine.string(text)),
                    value => limited(engine.to_number(value)?),
                }
            }
        }
        _ => time_of(&engine.given_parts(call)?),
    };
    engine.new_for(call.new_target, Basic::Date, Kind::Date(time))
}

fn now(engine: &mut Engine, _: Call) -> Fallible {
    Ok(Value::number(engine.clock.now()))
}

fn parse(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    Ok(Value::number(read(&text)))
}

fn utc(engine: &mut Engine, call: Call) -> Fallible {
    Ok(Value::number(time_of(&engine.given_parts(call)?)))
}

fn get<const PART: usize>(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.this_time(call)?;
    if time.is_nan() {
        return Ok(Value::Number(f64::NAN));
    }
    Ok(Value::number(parts(time)[PART] as f64))
}

fn set<const PART: usize>(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.this_time(call)?;
    let mut new: Vec<f64> = parts(if time.is_nan() { 0.0 } else { time })[..7]
        .iter()
        .map(|&part| part as f64)
        .collect();
    // Some of them take the next smaller parts too.
    let last = if PART < 3 { 3 } else { 7 };
    for at in 0..call.count.max(1) {
        let part = engine.to_number(call.get(engine, at))?;
        if PART + at < last {
            new[PART + at] = super::math::trunc(part);
        }
    }
    let new = if time.is_nan() && PART != 0 {
        f64::NAN
    } else {
        time_of(&new)
    };
    change(engine, call, new)
}

fn change(engine: &mut Engine, call: Call, time: f64) -> Fallible {
    engine.this_time(call)?;
    if let Value::Object(id) = call.this {
        engine.object_mut(id).kind = Kind::Date(time);
    }
    Ok(Value::number(time))
}

fn set_time(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.to_number(call.get(engine, 0))?;
    change(engine, call, limited(time))
}

fn own_time(engine: &mut Engine, call: Call) -> Fallible {
    engine.this_time(call).map(Value::number)
}

fn zone(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.this_time(call)?;
    Ok(Value::number(if time.is_nan() { time } else { 0.0 }))
}

fn short_year(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.this_time(call)?;
    if time.is_nan() {
        return Ok(Value::Number(time));
    }
    Ok(Value::number((parts(time)[0] - 1900) as f64))
}

fn day_text(time: f64) -> String {
    let [year, month, day, .., weekday] = parts(time);
    let (month, weekday) = (MONTHS[month as usize], DAYS[weekday as usize]);
    format!("{weekday} {month} {day:02} {year:04}")
}

fn clock_text(time: f64) -> String {
    let [_, _, _, hour, minute, second, ..] = parts(time);
    format!("{hour:02}:{minute:02}:{second:02} GMT+0000 (Coordinated Universal Time)")
}

fn long(time: f64) -> String {
    format!("{} {}", day_text(time), clock_text(time))
}

fn written(engine: &mut Engine, call: Call, write: fn(f64) -> String) -> Fallible {
    let time = engine.this_time(call)?;
    if time.is_nan() {
        return Ok(engine.text("Invalid Date"));
    }
    Ok(engine.text(&write(time)))
}

fn long_text(engine: &mut Engine, call: Call) -> Fallible {
    written(engine, call, long)
}

fn date_text(engine: &mut Engine, call: Call) -> Fallible {
    written(engine, call, day_text)
}

fn time_text(engine: &mut Engine, call: Call) -> Fallible {
    written(engine, call, clock_text)
}

fn world_text(engine: &mut Engine, call: Call) -> Fallible {
    written(engine, call, |time| {
        let [year, month, day, hour, minute, second, _, weekday] = parts(time);
        let (month, weekday) = (MONTHS[month as usize], DAYS[weekday as usize]);
        format!("{weekday}, {day:02} {month} {year:04} {hour:02}:{minute:02}:{second:02} GMT")
    })
}

fn to_standard(engine: &mut Engine, call: Call) -> Fallible {
    let time = engine.this_time(call)?;
    if time.is_nan() {
        return engine.fail(Basic::RangeError, "Invalid time value");
    }
    Ok(engine.text(&standard_text(time)))
}

fn to_json(engine: &mut Engine, call: Call) -> Fallible {
    if let Kind::Date(time) = *engine.kind(call.this) {
        if time.is_nan() {
            return Ok(Value::Null);
        }
        return Ok(engine.text(&standard_text(time)));
    }
    let method = engine.get_str(call.this, "toISOString")?;
    engine.call(method, call.this, &[])
}
