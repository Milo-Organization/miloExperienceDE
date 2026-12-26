//! Reads the lines with which servers and scripts set cookies, as in RFC 6265.

use super::site::{is_in, may_share};
use super::{Cookie, Reach};
use crate::pages::address::Address;
use alloc::string::ToString;

/// Longer ones are not kept.
const LONGEST: usize = 4096;
/// Nothing stays for more than 400 days without being set again.
const MOST_SECONDS: i64 = 400 * 24 * 3600;

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Reads a date like "Wed, 21 Oct 2026 07:28:00 GMT", in seconds since 1970. There are
/// many ways to write them, but the parts are always clear.
pub fn date(text: &str) -> Option<i64> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == ':';
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    for part in text.split(|c| !is_part(c)).filter(|part| !part.is_empty()) {
        let number = part.parse::<u64>().ok();
        if time.is_none() && part.contains(':') {
            let mut numbers = part.split(':').map(|part| part.parse::<u64>().ok());
            let (hour, minute) = (numbers.next()??, numbers.next()??);
            let second = numbers.next().unwrap_or(Some(0))?;
            if hour > 23 || minute > 59 || second > 59 {
                return None;
            }
            time = Some(hour * 3600 + minute * 60 + second);
        } else if day.is_none() && number.is_some_and(|number| number < 32) && part.len() < 3 {
            day = number;
        } else if month.is_none() && part.len() >= 3 && part.is_char_boundary(3) {
            let name = part[..3].to_ascii_lowercase();
            month = MONTHS.iter().position(|month| *month == name);
            if month.is_none() && year.is_none() {
                year = number;
            }
        } else if year.is_none() {
            year = number;
        }
    }
    let year = match year? {
        year @ 70..=99 => year + 1900,
        year @ 0..=69 => year + 2000,
        year => year,
    };
    if !(1601..=9999).contains(&year) {
        return None;
    }
    // Everything before 1970 is just as much over.
    if year < 1970 {
        return Some(0);
    }
    let days = day_number(year, month? as u64 + 1, day?);
    Some((days * 24 * 3600 + time?) as i64)
}

/// Counts the days since the first of January 1970.
fn day_number(year: u64, month: u64, day: u64) -> u64 {
    // Counting years from March puts the leap day at the end of each.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let leap_days = year / 4 - year / 100 + year / 400;
    (year * 365 + leap_days + (month * 153 + 2) / 5 + day).saturating_sub(719_469)
}

/// Reads a cookie that comes from this address. `now` is the time here, and
/// `their_now` the time on the clock of the server.
pub fn cookie(text: &str, from: &Address, now: i64, their_now: i64) -> Option<Cookie> {
    if text.chars().any(char::is_control) {
        return None;
    }
    let mut parts = text.split(';');
    let first = parts.next()?;
    let (name, value) = first.split_once('=').unwrap_or(("", first));
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() && value.is_empty() || name.len() + value.len() > LONGEST {
        return None;
    }
    let mut cookie = Cookie {
        name: name.to_string(),
        value: value.to_string(),
        host: from.host.clone(),
        is_exact: true,
        path: folder(&from.path).to_string(),
        until: None,
        is_secure: false,
        is_hidden: false,
        reach: Reach::Usual,
        number: 0,
    };
    let (mut age, mut end, mut has_path) = (None, None, false);
    for part in parts {
        let (kind, value) = part.split_once('=').unwrap_or((part, ""));
        let (kind, value) = (kind.trim(), value.trim());
        match kind.to_ascii_lowercase().as_str() {
            "max-age" => {
                let digits = value.strip_prefix('-').unwrap_or(value);
                if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
                    // Only numbers that are too large fail here.
                    let number = value.parse::<i64>().unwrap_or(MOST_SECONDS);
                    age = Some(if value.starts_with('-') { 0 } else { number });
                }
            }
            "expires" => end = date(value).or(end),
            "domain" => {
                let name = value
                    .strip_prefix('.')
                    .unwrap_or(value)
                    .to_ascii_lowercase();
                if name.is_empty() {
                    continue;
                }
                if !is_in(&from.host, &name) {
                    return None;
                }
                if may_share(&name) {
                    cookie.is_exact = false;
                    cookie.host = name;
                } else if name == from.host {
                    cookie.is_exact = true;
                } else {
                    return None;
                }
            }
            "path" => {
                has_path = value.starts_with('/');
                let path = if has_path { value } else { folder(&from.path) };
                cookie.path = path.to_string();
            }
            "secure" => cookie.is_secure = true,
            "httponly" => cookie.is_hidden = true,
            "samesite" => {
                cookie.reach = match value.to_ascii_lowercase().as_str() {
                    "strict" => Reach::Own,
                    "none" => Reach::All,
                    _ => Reach::Usual,
                };
            }
            _ => {}
        }
    }
    let left = age.or_else(|| end.map(|end| end - their_now));
    cookie.until = left.map(|left| now + left.clamp(0, MOST_SECONDS));
    if cookie.is_secure && !from.is_secure || cookie.reach == Reach::All && !cookie.is_secure {
        return None;
    }
    // These names promise something, so that nobody can fake them.
    let promise = if name.is_empty() { value } else { name };
    let starts = |start: &str| {
        let own = promise.get(..start.len());
        own.is_some_and(|own| own.eq_ignore_ascii_case(start))
    };
    let is_whole = cookie.is_secure && cookie.is_exact && has_path && cookie.path == "/";
    let is_fake = starts("__Secure-") && !cookie.is_secure || starts("__Host-") && !is_whole;
    if is_fake || name.is_empty() && (starts("__Secure-") || starts("__Host-")) {
        return None;
    }
    Some(cookie)
}

/// The path that a cookie has if nobody says another one.
fn folder(path: &str) -> &str {
    let path = path.split('?').next().unwrap_or("/");
    match path.rfind('/') {
        None | Some(0) => "/",
        Some(end) => &path[..end],
    }
}
