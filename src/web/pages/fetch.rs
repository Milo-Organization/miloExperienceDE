//! Gets pages and pictures from servers.

use super::address::Address;
use super::cookies::{self, Asker};
use super::gzip;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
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

/// What servers and scripts get to know about this browser. Many of them only talk to
/// something with this first word.
pub const NAME: &str = "Mozilla/5.0 (miloOS; x86_64) miloWeb/0.2";

/// What something is for. That decides about cookies.
#[derive(Clone)]
pub enum Purpose {
    /// Someone wants to see it, or to save it. If it was not their own idea, the page
    /// with the link or the form is here.
    Visit(Option<Address>),
    /// It is a part of this page.
    Part(Address),
}

/// Who gets the cookies that they set before. Other sites than that of the page never
/// do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gives {
    Nothing,
    /// Only the server that the page is from.
    OwnServer,
    Site,
}

/// What to ask a server for.
pub struct Question {
    pub address: Address,
    purpose: Purpose,
    pub gives: Gives,
    pub method: String,
    /// More lines for the header.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// The kinds of answers that make sense.
    wanted: &'static str,
    /// The page whose script asks. Servers decide whether others may read their
    /// answers.
    pub page: Option<Address>,
    /// The script knows that it cannot read the answer.
    pub is_open: bool,
    /// Only the server of the page may be asked.
    pub stays: bool,
}

impl Question {
    pub fn new(address: Address, wanted: &'static str, purpose: Purpose) -> Self {
        Self {
            address,
            purpose,
            gives: Gives::Site,
            method: "GET".to_string(),
            headers: Vec::new(),
            body: None,
            wanted,
            page: None,
            is_open: false,
            stays: false,
        }
    }

    /// Who asks, if cookies have any business here.
    fn asker(&self) -> Option<Asker<'_>> {
        let address = &self.address;
        let is_own = match &self.purpose {
            Purpose::Visit(from) => {
                let from = from.as_ref();
                from.is_none_or(|from| cookies::is_same_site(from, address))
            }
            Purpose::Part(page) => {
                let may = match self.gives {
                    Gives::Nothing => false,
                    Gives::OwnServer => page.start() == address.start(),
                    Gives::Site => cookies::is_same_site(page, address),
                };
                if !may {
                    return None;
                }
                true
            }
        };
        Some(Asker {
            address,
            is_own,
            is_harmless: matches!(&*self.method, "GET" | "HEAD"),
        })
    }

    /// Is the answer from somewhere else than the page?
    fn is_foreign(&self) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| page.start() != self.address.start())
    }

    /// Any page can ask like this without a script, so servers expect it.
    fn is_usual(&self) -> bool {
        let is_usual = |(name, value): &(String, String)| {
            let value = value.to_ascii_lowercase();
            match name.to_ascii_lowercase().as_str() {
                "accept" | "accept-language" | "content-language" => true,
                "content-type" => [
                    "application/x-www-form-urlencoded",
                    "multipart/form-data",
                    "text/plain",
                ]
                .iter()
                .any(|kind| value.starts_with(kind)),
                _ => false,
            }
        };
        matches!(&*self.method, "GET" | "HEAD" | "POST") && self.headers.iter().all(is_usual)
    }
}

/// Is this a device nearby, and not one that everybody can reach?
fn is_near(address: Ipv4Addr) -> bool {
    address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_unspecified()
}

/// The start of an answer. The content comes bit by bit.
pub struct Answer {
    /// Where it was in the end.
    pub address: Address,
    header: String,
    /// The number and the words that the server starts with.
    pub status: String,
    /// What the server says if it did not work, like "404 Not Found".
    pub problem: Option<String>,
    pub body: Body,
}

impl Answer {
    /// All lines of the header that the page may know about.
    pub fn headers(&self, is_foreign: bool) -> Vec<(String, String)> {
        const FREE: [&str; 6] = [
            "cache-control",
            "content-language",
            "content-length",
            "content-type",
            "expires",
            "last-modified",
        ];
        let more = find(&self.header, "access-control-expose-headers").unwrap_or("");
        let more = more.to_ascii_lowercase();
        let may = |name: &str| {
            !is_foreign
                || FREE.contains(&name)
                || more
                    .split(',')
                    .any(|known| known.trim() == name || known.trim() == "*")
        };
        let lines = self.header.lines().skip(1);
        let lines = lines.filter_map(|line| line.split_once(':'));
        let lines =
            lines.map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_string()));
        lines
            .filter(|(name, _)| may(name) && name != "set-cookie")
            .collect()
    }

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
    fn new(address: &Address, page: Option<&Address>) -> Result<Self, String> {
        let host = &address.host;
        let find = |host: &str| {
            network::look_up(host).map_err(|error| format!("cannot find {host}: {error}"))
        };
        let to = find(host)?;
        // Pages of the web have no business with the devices at home.
        if let Some(page) = page
            && page.host != *host
            && is_near(to)
            && !is_near(find(&page.host)?)
        {
            return Err(format!("{host} is a device nearby, and this page is not"));
        }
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

/// Asks for something. `form` is sent along if there is one.
pub fn get(
    address: &Address,
    form: Option<String>,
    wanted: &'static str,
    purpose: Purpose,
) -> Result<Answer, String> {
    let mut question = Question::new(address.clone(), wanted, purpose);
    if let Some(form) = form {
        question.method = "POST".to_string();
        let kind = "application/x-www-form-urlencoded".to_string();
        question.headers.push(("Content-Type".to_string(), kind));
        question.body = Some(form.into_bytes());
    }
    send(question)
}

/// Asks whether a page may ask something unusual.
fn ask_before(question: &Question, page: &Address) -> Result<(), String> {
    let purpose = question.purpose.clone();
    let mut before = Question::new(question.address.clone(), "*/*", purpose);
    before.gives = Gives::Nothing;
    before.method = "OPTIONS".to_string();
    before.page = Some(page.clone());
    let names: Vec<String> = question
        .headers
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    let mut add = |name: &str, value: String| before.headers.push((name.to_string(), value));
    add("Access-Control-Request-Method", question.method.clone());
    if !names.is_empty() {
        add("Access-Control-Request-Headers", names.join(","));
    }
    let (header, _) = ask(&before)?;
    may_read(&header, page, question.asker().is_some())?;
    let allowed = |line: &str, name: &str| {
        let list = find(&header, line).unwrap_or("").to_ascii_lowercase();
        list.split(',')
            .any(|one| one.trim() == "*" || one.trim() == name)
    };
    let method = question.method.to_ascii_lowercase();
    let is_fine = matches!(&*method, "get" | "head" | "post")
        || allowed("access-control-allow-methods", &method);
    let names = names.iter().filter(|name| !name.starts_with("accept"));
    let mut names = names.filter(|name| *name != "content-language");
    if is_fine && names.all(|name| allowed("access-control-allow-headers", name)) {
        Ok(())
    } else {
        Err("the server does not want this from other pages".to_string())
    }
}

/// Fails if a server does not let this page read its answers. With cookies, it has to
/// say so clearly.
fn may_read(header: &str, page: &Address, has_cookies: bool) -> Result<(), String> {
    let allowed = find(header, "access-control-allow-origin").unwrap_or("");
    let knows = find(header, "access-control-allow-credentials") == Some("true");
    let is_allowed = if has_cookies {
        allowed == page.start() && knows
    } else {
        allowed == "*" || allowed == page.start()
    };
    if is_allowed {
        return Ok(());
    }
    Err("the server does not let this page read its answers".to_string())
}

/// Asks for something, and goes where the servers say that it is.
pub fn send(mut question: Question) -> Result<Answer, String> {
    let mut is_foreign = false;
    for _ in 0..MOST_MOVES {
        if let Some(page) = question.page.clone() {
            if page.is_secure && !question.address.is_secure {
                return Err(
                    "a secure page cannot ask someone without a secure connection".to_string(),
                );
            }
            is_foreign |= question.is_foreign();
            if is_foreign && question.stays {
                return Err("this may only ask the server of the page".to_string());
            }
            if question.is_foreign() && !question.is_open && !question.is_usual() {
                ask_before(&question, &page)?;
            }
        }
        let (header, body) = ask(&question)?;
        let asker = question.asker();
        if asker.is_some() {
            let lines = all(&header, "set-cookie");
            cookies::take(&question.address, lines, find(&header, "date"));
        }
        let has_cookies = asker.is_some();
        if let Some(page) = question
            .page
            .as_ref()
            .filter(|_| is_foreign && !question.is_open)
        {
            may_read(&header, page, has_cookies)?;
        }
        let address = &question.address;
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
                question.body = None;
                question
                    .headers
                    .retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
                if question.method != "HEAD" {
                    question.method = "GET".to_string();
                }
            }
            if question.body.is_some()
                && (&next.host, next.port, next.is_secure)
                    != (&address.host, address.port, address.is_secure)
            {
                return Err(format!("it wants to send the form on to {}", next.host));
            }
            if next.start() != address.start() {
                let is_secret = |name: &str| name.eq_ignore_ascii_case("authorization");
                question.headers.retain(|(name, _)| !is_secret(name));
            }
            // Who was on another site on the way does not come back with cookies.
            if let Purpose::Part(page) = &question.purpose
                && !cookies::is_same_site(page, &next)
            {
                question.gives = Gives::Nothing;
            }
            question.address = next;
            continue;
        }
        return Ok(Answer {
            address: question.address,
            header,
            status: status.clone(),
            problem: (!status.starts_with('2')).then_some(status),
            body,
        });
    }
    Err("the servers send us in circles".to_string())
}

/// The value of a line in a header.
fn find<'a>(header: &'a str, wanted: &str) -> Option<&'a str> {
    all(header, wanted).next()
}

/// The values of all lines with this name.
fn all<'a>(header: &'a str, wanted: &str) -> impl Iterator<Item = &'a str> {
    let lines = header.lines().skip(1);
    lines.filter_map(move |line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case(wanted).then_some(value.trim())
    })
}

/// Asks one server, and returns the header. The content is still to come.
fn ask(question: &Question) -> Result<(String, Body), String> {
    let Question {
        address, method, ..
    } = question;
    let mut link = Link::new(address, question.page.as_ref())?;
    let mut content = String::new();
    let has = |wanted: &str| {
        let mut names = question.headers.iter().map(|(name, _)| name);
        names.any(|name| name.eq_ignore_ascii_case(wanted))
    };
    if !has("accept") {
        content.push_str(&format!("Accept: {}\r\n", question.wanted));
    }
    if !has("accept-language") {
        content.push_str("Accept-Language: en\r\n");
    }
    if !has("accept-encoding") {
        content.push_str("Accept-Encoding: gzip\r\n");
    }
    if let Some(page) = &question.page
        && (question.is_foreign() || !matches!(&**method, "GET" | "HEAD"))
    {
        content.push_str(&format!("Origin: {}\r\n", page.start()));
    } else if let Purpose::Visit(Some(page)) = &question.purpose
        && question.body.is_some()
    {
        // Servers want to know which page a form was on.
        content.push_str(&format!("Origin: {}\r\n", page.start()));
    }
    if let Some(cookies) = question.asker().and_then(|asker| cookies::wanted(&asker)) {
        content.push_str(&format!("Cookie: {cookies}\r\n"));
    }
    for (name, value) in &question.headers {
        // Nothing may add lines of its own.
        let is_fine = |text: &str| !text.contains(['\r', '\n', '\0']);
        if is_fine(name) && is_fine(value) {
            content.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = &question.body {
        content.push_str(&format!("Content-Length: {}\r\n", body.len()));
    } else if !matches!(&**method, "GET" | "HEAD" | "OPTIONS") {
        content.push_str("Content-Length: 0\r\n");
    }
    let request = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {NAME}\r\n\
         Connection: close\r\n{content}\r\n",
        address.path,
        address.host_and_port()
    );
    let mut request = request.into_bytes();
    request.extend_from_slice(question.body.as_deref().unwrap_or(&[]));
    link.send(&request).map_err(broken)?;

    let mut body = Body {
        link,
        buffer: vec![0; PART],
        start: 0,
        end: 0,
        left: Left::Unknown,
        is_packed: false,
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
    let status = header.split(' ').nth(1).unwrap_or("");
    let packed = find(&header, "content-encoding").unwrap_or("");
    body.is_packed = ["gzip", "x-gzip"]
        .iter()
        .any(|name| packed.eq_ignore_ascii_case(name));
    body.left = if method == "HEAD" || matches!(status, "204" | "304") {
        Left::Known(0)
    } else if kind.is_some_and(|kind| kind.eq_ignore_ascii_case("chunked")) {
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
    /// Only `read_all` unpacks it.
    pub is_packed: bool,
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
        // Some servers say that it is packed when nothing comes at all.
        if self.is_packed && !data.is_empty() {
            return gzip::unpack(&data, MOST).map_err(str::to_string);
        }
        Ok(data)
    }
}
