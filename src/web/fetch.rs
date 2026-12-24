//! Gets pages and pictures from servers.

use super::address::Address;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use uno::network::{self, Connection};
use uno::tls::{self, Problem};

/// The longest wait for each part of an answer, in milliseconds.
const TIMEOUT: u64 = 15_000;
/// More than this does not get into the memory.
pub const MOST: usize = 16 << 20;
const MOST_HEADER: usize = 64 << 10;
/// The longest line with the size of a part.
const MOST_LINE: usize = 1 << 10;
/// How often a server can send us somewhere else.
const MOST_MOVES: usize = 8;

/// The start of an answer. The content comes bit by bit.
pub struct Answer {
    /// Where it was in the end.
    pub address: Address,
    header: String,
    /// What the server says if it did not work, like "404 Not Found".
    pub problem: Option<String>,
    pub body: Body,
}

impl Answer {
    /// Like "text/html; charset=utf-8", in small letters.
    pub fn kind(&self) -> String {
        let kind = find(&self.header, "content-type");
        kind.unwrap_or("").to_ascii_lowercase()
    }

    /// Whether to save it, and which name it should have.
    pub fn disposition(&self) -> &str {
        find(&self.header, "content-disposition").unwrap_or("")
    }

    /// How large the content is, if the server says so.
    pub fn length(&self) -> Option<u64> {
        find(&self.header, "content-length")?.parse().ok()
    }
}

enum Link {
    Plain(Connection),
    Secure(alloc::boxed::Box<tls::Connection>),
}

impl Link {
    fn new(address: &Address) -> Result<Self, String> {
        let host = &address.host;
        let to = network::look_up(host).map_err(|error| format!("cannot find {host}: {error}"))?;
        let connection = Connection::new((to, address.port), TIMEOUT)
            .map_err(|error| format!("cannot connect to {host}: {error}"))?;
        if !address.is_secure {
            return Ok(Self::Plain(connection));
        }
        match tls::Connection::new(connection, host, TIMEOUT) {
            Ok(connection) => Ok(Self::Secure(alloc::boxed::Box::new(connection))),
            Err(problem) => Err(format!(
                "there is no secure connection to {host}: {}",
                problem.message()
            )),
        }
    }

    fn send(&mut self, data: &[u8]) -> Result<(), Problem> {
        match self {
            Self::Plain(connection) => Ok(connection.send(data)?),
            Self::Secure(connection) => connection.send(data),
        }
    }

    fn receive(&mut self, buffer: &mut [u8]) -> Result<usize, Problem> {
        match self {
            Self::Plain(connection) => Ok(connection.receive(buffer, TIMEOUT)?),
            Self::Secure(connection) => connection.receive(buffer, TIMEOUT),
        }
    }
}

/// Asks for something, and goes where the servers say that it is. `form` is sent
/// to the first one.
pub fn get(address: &Address, mut form: Option<String>, wanted: &str) -> Result<Answer, String> {
    let mut address = address.clone();
    for _ in 0..MOST_MOVES {
        let (header, body) = ask(&address, form.as_deref(), wanted)?;
        let mut lines = header.lines();
        let status = lines.next().and_then(|line| line.split_once(' '));
        let status = status.map_or("", |(_, status)| status).trim().to_string();
        if status.starts_with('3')
            && let Some(place) = find(&header, "location")
        {
            let next = address.join(place);
            let mut next =
                next.ok_or_else(|| format!("it is at \"{place}\", which we cannot open"))?;
            if next.part.is_empty() {
                next.part = address.part.clone();
            }
            // Only these two want the form once more. Nobody else gets it.
            if !status.starts_with("307") && !status.starts_with("308") {
                form = None;
            }
            if form.is_some()
                && (&next.host, next.port, next.is_secure)
                    != (&address.host, address.port, address.is_secure)
            {
                return Err(format!("it wants to send the form on to {}", next.host));
            }
            address = next;
            continue;
        }
        return Ok(Answer {
            address,
            header,
            problem: (!status.starts_with('2')).then_some(status),
            body,
        });
    }
    Err("the servers send us in circles".to_string())
}

/// The value of a line in a header.
fn find<'a>(header: &'a str, wanted: &str) -> Option<&'a str> {
    let mut lines = header.lines().skip(1);
    let line = lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case(wanted).then_some(value)
    });
    line.map(str::trim)
}

/// Asks one server, and returns the header. The content is still to come.
fn ask(address: &Address, form: Option<&str>, wanted: &str) -> Result<(String, Body), String> {
    let mut link = Link::new(address)?;
    let method = if form.is_some() { "POST" } else { "GET" };
    let content = form.map_or(String::new(), |form| {
        let length = form.len();
        format!("Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {length}\r\n")
    });
    let request = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: miloOS web/0.1\r\n\
         Accept: {wanted}\r\nAccept-Language: en\r\nConnection: close\r\n{content}\r\n",
        address.path,
        address.host_and_port()
    );
    let request = request + form.unwrap_or("");
    link.send(request.as_bytes()).map_err(broken)?;

    let mut body = Body {
        link,
        buffer: vec![0; PART],
        start: 0,
        end: 0,
        left: Left::Unknown,
    };
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        header.push(body.byte()?.ok_or("the answer makes no sense")?);
        if header.len() > MOST_HEADER {
            return Err("the answer makes no sense".to_string());
        }
    }
    let header = String::from_utf8_lossy(&header).into_owned();
    let kind = find(&header, "transfer-encoding");
    body.left = if kind.is_some_and(|kind| kind.eq_ignore_ascii_case("chunked")) {
        Left::Size
    } else {
        match find(&header, "content-length") {
            Some(length) => Left::Known(length.parse().map_err(|_| "the answer makes no sense")?),
            None => Left::Unknown,
        }
    };
    Ok((header, body))
}

fn broken(problem: Problem) -> String {
    problem.message().to_string()
}

/// How much comes at once, at most.
const PART: usize = 16 << 10;

/// How much of the content is still to come.
#[derive(Clone, Copy)]
enum Left {
    Known(u64),
    /// It ends with the connection.
    Unknown,
    /// A line with the size of the next part comes now.
    Size,
    /// The rest of a part. More parts come after it.
    Part(u64),
}

/// The content of an answer, which arrives while someone reads it.
pub struct Body {
    link: Link,
    buffer: Vec<u8>,
    /// What nobody has read yet.
    start: usize,
    end: usize,
    left: Left,
}

impl Body {
    /// Waits for something if there is nothing. Returns whether there is now.
    fn fill(&mut self) -> Result<bool, String> {
        if self.start == self.end {
            self.start = 0;
            self.end = match self.link.receive(&mut self.buffer) {
                Ok(count) => count,
                // Some servers never say that this is the end.
                Err(Problem::Cut) => 0,
                Err(problem) => return Err(broken(problem)),
            };
        }
        Ok(self.start < self.end)
    }

    fn byte(&mut self) -> Result<Option<u8>, String> {
        if !self.fill()? {
            return Ok(None);
        }
        self.start += 1;
        Ok(Some(self.buffer[self.start - 1]))
    }

    /// Reads the size of the next part, in a line of its own.
    fn size(&mut self) -> Result<u64, String> {
        const MISSING: &str = "a part of the answer is missing";
        let mut line = Vec::new();
        loop {
            match self.byte()?.ok_or(MISSING)? {
                b'\n' => break,
                byte if line.len() < MOST_LINE => line.push(byte),
                _ => return Err(MISSING.to_string()),
            }
        }
        let line = str::from_utf8(&line).unwrap_or("");
        let size = line.split(';').next().unwrap_or("").trim();
        u64::from_str_radix(size, 16).map_err(|_| MISSING.to_string())
    }

    /// Finds out how much can be read now, which is zero at the end.
    fn ready(&mut self) -> Result<usize, String> {
        if let Left::Size = self.left {
            self.left = match self.size()? {
                0 => Left::Known(0),
                size => Left::Part(size),
            };
        }
        let left = match self.left {
            Left::Known(0) => return Ok(0),
            Left::Known(left) | Left::Part(left) => left,
            _ => u64::MAX,
        };
        if !self.fill()? {
            return match self.left {
                Left::Unknown => Ok(0),
                _ => Err("the connection ended too early".to_string()),
            };
        }
        let count = (self.end - self.start) as u64;
        Ok(count.min(left) as usize)
    }

    /// The start of what comes next. It can still be read afterwards.
    pub fn peek(&mut self) -> Result<&[u8], String> {
        let count = self.ready()?;
        Ok(&self.buffer[self.start..self.start + count])
    }

    /// Adds the next bit to `data`. Returns whether there was one.
    pub fn read(&mut self, data: &mut Vec<u8>) -> Result<bool, String> {
        let count = self.ready()?;
        data.try_reserve(count).map_err(|_| "not enough memory")?;
        data.extend_from_slice(&self.buffer[self.start..self.start + count]);
        self.start += count;
        match &mut self.left {
            Left::Known(left) => *left -= count as u64,
            Left::Part(left) => {
                *left -= count as u64;
                if *left == 0 {
                    // An empty line is after each part.
                    let end = [self.byte()?, self.byte()?];
                    if end != [Some(b'\r'), Some(b'\n')] {
                        return Err("a part of the answer is missing".to_string());
                    }
                    self.left = Left::Size;
                }
            }
            _ => {}
        }
        Ok(count > 0)
    }

    /// Reads all of it.
    pub fn read_all(mut self) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        while self.read(&mut data)? {
            if data.len() > MOST {
                return Err("it is too large".to_string());
            }
        }
        Ok(data)
    }
}
