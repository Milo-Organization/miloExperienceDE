//! Addresses of pages, like "https://example.com/folder/page?question#part".

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Address {
    pub is_secure: bool,
    /// Without the port.
    pub host: String,
    pub port: u16,
    /// Starts with a slash, and can have a question in it.
    pub path: String,
    /// The part of the page after "#".
    pub part: String,
}

impl Address {
    /// Only knows whole addresses of the web.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (kind, rest) = text.split_once("://")?;
        let is_secure = kind.eq_ignore_ascii_case("https");
        if !is_secure && !kind.eq_ignore_ascii_case("http") {
            return None;
        }
        let (rest, part) = rest.split_once('#').unwrap_or((rest, ""));
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (host, path) = rest.split_at(end);
        // A name before an "@" could look like the host, but it is not.
        if host.contains('@') {
            return None;
        }
        let (host, port) = match host.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (host, if is_secure { 443 } else { 80 }),
        };
        let is_fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        if host.is_empty() || host.len() > 253 || !host.chars().all(is_fine) {
            return None;
        }
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(Self {
            is_secure,
            host: host.to_ascii_lowercase(),
            port,
            path: format!("{slash}{}", encode(path, "")),
            part: part.to_string(),
        })
    }

    /// Follows a link on the page with this address.
    pub fn join(&self, link: &str) -> Option<Self> {
        // Line breaks in links mean nothing.
        let link: String = link.trim().replace(['\n', '\r', '\t'], "");
        let start = self.start();
        if let Some(rest) = link.strip_prefix("//") {
            let kind = if self.is_secure { "https" } else { "http" };
            return Self::parse(&format!("{kind}://{rest}"));
        }
        if let Some(part) = link.strip_prefix('#') {
            return Some(Self {
                part: part.to_string(),
                ..self.clone()
            });
        }
        let first = link.find([':', '/', '?', '#']);
        if first.is_some_and(|at| link[at..].starts_with(':')) {
            return Self::parse(&link);
        }
        let path = self.path.split('?').next().unwrap_or("/");
        let whole = if link.starts_with('/') {
            link
        } else if link.is_empty() || link.starts_with('?') {
            format!("{path}{link}")
        } else {
            let folder = path.rfind('/').map_or("/", |at| &path[..=at]);
            format!("{folder}{link}")
        };
        let end = whole.find(['?', '#']).unwrap_or(whole.len());
        let (path, rest) = whole.split_at(end);
        Self::parse(&format!("{start}{}{rest}", without_dots(path)))
    }

    /// Everything before the path.
    pub fn start(&self) -> String {
        let kind = if self.is_secure { "https" } else { "http" };
        format!("{kind}://{}", self.host_and_port())
    }

    /// The port is only there if it is not the usual one.
    pub fn host_and_port(&self) -> String {
        match (self.is_secure, self.port) {
            (true, 443) | (false, 80) => self.host.clone(),
            (_, port) => format!("{}:{port}", self.host),
        }
    }

    /// Is it the same page, whatever part of it?
    pub fn is_same_page(&self, other: &Self) -> bool {
        self.start() == other.start() && self.path == other.path
    }
}

impl core::fmt::Display for Address {
    fn fmt(&self, to: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(to, "{}{}", self.start(), self.path)?;
        if !self.part.is_empty() {
            write!(to, "#{}", self.part)?;
        }
        Ok(())
    }
}

/// Takes "." and ".." out of a path.
fn without_dots(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = path.split('/').skip(1).peekable();
    while let Some(part) = rest.next() {
        let is_last = rest.peek().is_none();
        match part {
            "." | ".." => {
                if part == ".." {
                    parts.pop();
                }
                if is_last {
                    parts.push("");
                }
            }
            _ => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Writes characters that have no place in addresses as "%" and their number.
/// `also` has more of them.
pub fn encode(text: &str, also: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for byte in text.bytes() {
        let is_fine = byte.is_ascii_graphic()
            && !b"\"<>\\^`{|}".contains(&byte)
            && !also.as_bytes().contains(&byte);
        if is_fine {
            result.push(byte.into());
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}
