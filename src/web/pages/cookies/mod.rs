//! Cookies: small texts that servers give to the browser, and get back with everything
//! that it asks them for. This is how they know who is signed in.
//!
//! Only the page itself and its own site take part. Pictures and scripts from somewhere
//! else never get any, so nobody can follow someone from site to site with them.

mod read;
pub mod site;

use super::address::Address;
use super::keep;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use site::{is_in, site};
use uno::sync::Mutex;

/// The most for a site and for all of them. The oldest ones go first.
const MOST_OF_SITE: usize = 180;
const MOST: usize = 3000;
const FILE: &str = "cookies.txt";

/// Which requests that start on another site get a cookie.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// None of them.
    Own,
    /// Following a link does, but sending a form does not.
    Usual,
    All,
}

#[derive(Clone, Debug)]
pub struct Cookie {
    name: String,
    value: String,
    host: String,
    /// Only this host gets it, and none of those below.
    is_exact: bool,
    path: String,
    /// When it is over, in seconds since 1970. Without that, it is gone when the
    /// browser closes.
    until: Option<i64>,
    /// Never leaves without a secure connection.
    is_secure: bool,
    /// Scripts do not get to see it.
    is_hidden: bool,
    reach: Reach,
    /// Those that came earlier have a lower one.
    number: u64,
}

/// What makes a cookie another one: the host, whether it is only for that, the path
/// and the name.
type Key = (String, bool, String, String);

impl Cookie {
    fn key(&self) -> Key {
        let (host, path) = (self.host.clone(), self.path.clone());
        (host, self.is_exact, path, self.name.clone())
    }

    fn is_for(&self, who: &Asker) -> bool {
        let address = who.address;
        let path = address.path.split('?').next().unwrap_or("/");
        let is_below = path.strip_prefix(&*self.path).is_some_and(|rest| {
            rest.is_empty() || self.path.ends_with('/') || rest.starts_with('/')
        });
        let is_host = if self.is_exact {
            self.host == address.host
        } else {
            is_in(&address.host, &self.host)
        };
        let may_go =
            who.is_own || self.reach == Reach::All || self.reach == Reach::Usual && who.is_harmless;
        is_host && is_below && may_go && (address.is_secure || !self.is_secure)
    }

    /// One line for the file. No part can have a tab in it.
    fn line(&self) -> Option<String> {
        let until = self.until?;
        let flags: String = [
            (self.is_exact, 'e'),
            (self.is_secure, 's'),
            (self.is_hidden, 'h'),
            (self.reach == Reach::Own, 'o'),
            (self.reach == Reach::All, 'a'),
        ]
        .iter()
        .filter_map(|&(is_on, flag)| is_on.then_some(flag))
        .collect();
        let Self {
            name,
            value,
            host,
            path,
            ..
        } = self;
        Some(format!(
            "{host}\t-{flags}\t{path}\t{until}\t{name}\t{value}\n"
        ))
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.splitn(6, '\t').map(ToString::to_string);
        let (host, flags, path) = (parts.next()?, parts.next()?, parts.next()?);
        let until = parts.next()?.parse().ok()?;
        Some(Self {
            host,
            path,
            until: Some(until),
            name: parts.next()?,
            value: parts.next()?,
            is_exact: flags.contains('e'),
            is_secure: flags.contains('s'),
            is_hidden: flags.contains('h'),
            reach: match () {
                () if flags.contains('o') => Reach::Own,
                () if flags.contains('a') => Reach::All,
                () => Reach::Usual,
            },
            number: 0,
        })
    }
}

/// Who asks for something, and where.
pub struct Asker<'a> {
    pub address: &'a Address,
    /// It started on the same site, or someone typed the address.
    pub is_own: bool,
    /// It opens a page and changes nothing.
    pub is_harmless: bool,
}

/// Are these two on the same site, and equally secure?
pub fn is_same_site(one: &Address, two: &Address) -> bool {
    one.is_secure == two.is_secure && site(&one.host) == site(&two.host)
}

struct Jar {
    cookies: BTreeMap<Key, Cookie>,
    next: u64,
    /// What changed since the file was written. Another window can change it as well.
    changed: Vec<Key>,
    /// When the first of these changes was, in milliseconds.
    since: Option<u64>,
}

static JAR: Mutex<Jar> = Mutex::new(Jar {
    cookies: BTreeMap::new(),
    next: 0,
    changed: Vec::new(),
    since: None,
});

fn now() -> i64 {
    uno::time().unwrap_or(0) as i64
}

impl Jar {
    fn put(&mut self, mut cookie: Cookie, from: &Address, is_script: bool) {
        let key = cookie.key();
        let old = self.cookies.get(&key);
        if is_script && (cookie.is_hidden || old.is_some_and(|old| old.is_hidden)) {
            return;
        }
        // Without a secure connection, nobody can replace what came over one.
        let covers = |old: &Cookie| {
            old.is_secure
                && old.name == cookie.name
                && (is_in(&old.host, &cookie.host) || is_in(&cookie.host, &old.host))
                && cookie.path.starts_with(&*old.path)
        };
        if !from.is_secure && self.cookies.values().any(covers) {
            return;
        }
        cookie.number = old.map_or(self.next, |old| old.number);
        self.next += 1;
        // Those that are gone with the browser are no business of the file.
        if cookie.until.is_some() || old.is_some_and(|old| old.until.is_some()) {
            self.note(key.clone());
        }
        if cookie.until.is_some_and(|until| until <= now()) {
            self.cookies.remove(&key);
            return;
        }
        let site = site(&cookie.host).to_string();
        self.cookies.insert(key, cookie);
        self.make_room(MOST_OF_SITE, |host| self::site::site(host) == site);
        self.make_room(MOST, |_| true);
    }

    fn note(&mut self, key: Key) {
        if !self.changed.contains(&key) {
            self.changed.push(key);
        }
        self.since.get_or_insert_with(uno::uptime);
    }

    /// Forgets the oldest ones if there are too many of a kind.
    fn make_room(&mut self, most: usize, is_kind: impl Fn(&str) -> bool) {
        if self.cookies.len() <= most {
            return;
        }
        let all = self.cookies.iter().filter(|(key, _)| is_kind(&key.0));
        let mut all: Vec<(u64, Key)> = all.map(|(key, one)| (one.number, key.clone())).collect();
        if all.len() <= most {
            return;
        }
        all.sort_unstable();
        all.truncate(all.len() - most);
        for (_, key) in all {
            self.cookies.remove(&key);
            self.note(key);
        }
    }

    fn found(&mut self, who: &Asker, is_script: bool) -> String {
        let now = now();
        self.cookies
            .retain(|_, cookie| cookie.until.is_none_or(|until| until > now));
        let all = self.cookies.values();
        let mut all: Vec<&Cookie> = all
            .filter(|cookie| cookie.is_for(who) && !(is_script && cookie.is_hidden))
            .collect();
        // The ones for a certain folder come first.
        all.sort_by_key(|cookie| (core::cmp::Reverse(cookie.path.len()), cookie.number));
        let texts = all.iter().map(|cookie| match &*cookie.name {
            "" => cookie.value.clone(),
            name => format!("{name}={}", cookie.value),
        });
        texts.collect::<Vec<_>>().join("; ")
    }
}

/// The cookies for a request, as in the header.
pub fn wanted(who: &Asker) -> Option<String> {
    let text = JAR.lock().found(who, false);
    (!text.is_empty()).then_some(text)
}

/// Takes what a server sets. `date` is the time that it says to have.
pub fn take<'a>(from: &Address, lines: impl Iterator<Item = &'a str>, date: Option<&str>) {
    let now = now();
    let their_now = date.and_then(read::date).unwrap_or(now);
    for line in lines {
        if let Some(cookie) = read::cookie(line, from, now, their_now) {
            JAR.lock().put(cookie, from, false);
        }
    }
}

/// What the scripts of a page get to see.
pub fn for_script(page: &Address) -> String {
    let who = Asker {
        address: page,
        is_own: true,
        is_harmless: true,
    };
    JAR.lock().found(&who, true)
}

/// A script sets one.
pub fn set_by_script(page: &Address, text: &str) {
    let now = now();
    if let Some(cookie) = read::cookie(text, page, now, now) {
        JAR.lock().put(cookie, page, true);
    }
}

/// Reads those from before.
pub fn load() {
    let mut jar = JAR.lock();
    for cookie in saved() {
        let number = jar.next;
        jar.next += 1;
        jar.cookies
            .insert(cookie.key(), Cookie { number, ..cookie });
    }
}

fn saved() -> Vec<Cookie> {
    let text = keep::read(FILE).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    text.lines().filter_map(Cookie::from_line).collect()
}

/// Writes down what changed, if that was a moment ago or if the browser closes.
pub fn save(is_last: bool) {
    let mut jar = JAR.lock();
    if !jar
        .since
        .is_some_and(|since| is_last || uno::uptime() >= since + keep::DELAY)
    {
        return;
    }
    jar.since = None;
    // Another window may have written new ones since then, and those stay.
    let mut all: BTreeMap<Key, Cookie> = saved()
        .into_iter()
        .map(|cookie| (cookie.key(), cookie))
        .collect();
    for key in core::mem::take(&mut jar.changed) {
        match jar
            .cookies
            .get(&key)
            .filter(|cookie| cookie.until.is_some())
        {
            Some(cookie) => drop(all.insert(key, cookie.clone())),
            None => drop(all.remove(&key)),
        }
    }
    let now = now();
    all.retain(|_, cookie| cookie.until.is_some_and(|until| until > now));
    let text: String = all.values().filter_map(Cookie::line).collect();
    keep::write(FILE, text.as_bytes());
}

/// Forgets the cookies of a site, or all of them.
pub fn forget(host: Option<&str>) {
    let mut jar = JAR.lock();
    let mut keys: Vec<Key> = jar.cookies.keys().cloned().collect();
    keys.extend(saved().iter().map(Cookie::key));
    for key in keys {
        if host.is_none_or(|host| site(&key.0) == site(host)) {
            jar.cookies.remove(&key);
            jar.note(key);
        }
    }
    drop(jar);
    save(true);
}
