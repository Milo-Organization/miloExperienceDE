//! Loads pages and pictures in threads, so that the window never waits.

use super::address::Address;
use super::document::Document;
use super::fetch::{self, Answer, Purpose};
use super::html;
use crate::pictures::{self, Source};
use crate::sound;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use uno::Error;
use uno::threads::{self, Thread};

/// Secure connections and pictures need more than threads usually have.
pub const STACK: usize = 1 << 20;

const PAGES: &str = "text/html,application/xhtml+xml,text/plain;q=0.9,image/jpeg;q=0.8,image/webp;q=0.8,\
                     image/png;q=0.8,*/*;q=0.5";

pub enum Content {
    Page(Box<Document>),
    Picture(Box<Document>, Source),
    /// The page only has something to play.
    Sound(Box<Document>),
    /// Something to save. Only the start of it is there.
    File(Box<Answer>),
}

pub struct Loaded {
    /// Where it was in the end.
    pub address: Address,
    /// Or why there is nothing.
    pub content: Result<Content, String>,
}

pub type PageThread = Thread<Loaded>;
pub type PictureThread = Thread<Option<Source>>;

/// `from` is the page that wants to go there. Without one, it is the idea of someone
/// who typed the address.
pub fn page(
    address: Address,
    answer: Option<String>,
    from: Option<Address>,
) -> Result<PageThread, Error> {
    let get = move |address: &Address| fetch::get(address, answer, PAGES, Purpose::Visit(from));
    threads::start_with_stack(STACK, move || match get(&address) {
        Ok(answer) => Loaded {
            address: answer.address.clone(),
            content: read(answer),
        },
        Err(problem) => Loaded {
            address,
            content: Err(problem),
        },
    })
}

/// Gets a picture for a page.
pub fn picture(address: Address, page: Address) -> Result<PictureThread, Error> {
    threads::start_with_stack(STACK, move || {
        let purpose = Purpose::Part(page);
        let answer = fetch::get(&address, None, pictures::WANTED, purpose).ok()?;
        if answer.problem.is_some() {
            return None;
        }
        pictures::read(&answer.body.read_all().ok()?).ok()
    })
}

/// What to do with an answer.
#[derive(PartialEq, Eq)]
enum Use {
    Page,
    Text,
    Picture,
    Sound,
    Save,
}

/// Decides that from what the server says, and from the start of the content.
fn choose(answer: &mut Answer) -> Result<Use, String> {
    let disposition = answer.disposition().to_ascii_lowercase();
    if disposition.starts_with("attachment") {
        return Ok(Use::Save);
    }
    let kind = answer.kind();
    let is_large = answer
        .length()
        .is_some_and(|length| length > fetch::MOST as u64);
    let is_text = ["text/", "json", "javascript", "xml"];
    Ok(if sound::can_play(&kind) {
        Use::Sound
    } else if is_large {
        Use::Save
    } else if kind.contains("html") {
        Use::Page
    } else if pictures::KINDS.iter().any(|known| kind.starts_with(known)) {
        Use::Picture
    } else if kind.starts_with("image/") {
        Use::Save
    } else if is_text.iter().any(|text| kind.contains(text)) {
        Use::Text
    } else if kind.is_empty() {
        let start = answer.body.peek()?;
        let text = String::from_utf8_lossy(&start[..start.len().min(512)]).to_ascii_lowercase();
        if text.contains("<html") || text.contains("<!doctype html") {
            Use::Page
        } else if start.contains(&0) {
            Use::Save
        } else {
            Use::Text
        }
    } else {
        Use::Save
    })
}

fn read(mut answer: Answer) -> Result<Content, String> {
    let what = choose(&mut answer)?;
    let (address, kind) = (answer.address.clone(), answer.kind());
    // Servers often explain a problem with a page of their own.
    let says = |problem| Err(format!("the server says: {problem}"));
    let page = match (what, answer.problem.take()) {
        (Use::Picture | Use::Sound | Use::Save, Some(problem)) => return says(problem),
        (Use::Save, None) => return Ok(Content::File(Box::new(answer))),
        // The page loads it once more, while it plays.
        (Use::Sound, None) if kind.starts_with("video/") => {
            return Ok(Content::Sound(Box::new(Document::film(&address))));
        }
        (Use::Sound, None) => return Ok(Content::Sound(Box::new(Document::sound(&address)))),
        (Use::Picture, None) => {
            let picture = pictures::read(&answer.body.read_all()?)
                .map_err(|problem| format!("cannot show this picture: {problem}"))?;
            return Ok(Content::Picture(
                Box::new(Document::picture(&address)),
                picture,
            ));
        }
        (what, problem) => {
            let text = html::to_text(&answer.body.read_all()?, &kind);
            if let Some(problem) = problem.filter(|_| text.trim().is_empty()) {
                return says(problem);
            }
            if what == Use::Page {
                Document::new(&text, &address)
            } else {
                Document::plain(&text, &address)
            }
        }
    };
    Ok(Content::Page(Box::new(page)))
}

/// What is in an address that has everything in itself, as in "data:image/png,…".
pub fn data_of(address: &str) -> Option<Vec<u8>> {
    let (head, data) = address.strip_prefix("data:")?.split_once(',')?;
    let bytes = decoded_bytes(data);
    if !head.ends_with(";base64") {
        return Some(bytes);
    }
    let (mut result, mut bits, mut count) = (Vec::new(), 0u32, 0);
    for byte in bytes {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            result.push((bits >> count) as u8);
        }
    }
    Some(result)
}

/// Takes away the "%" and numbers that addresses have for some characters.
fn decoded_bytes(text: &str) -> Vec<u8> {
    let text = text.as_bytes();
    let mut bytes = Vec::with_capacity(text.len());
    let mut place = 0;
    while place < text.len() {
        let digit = |at: usize| char::from(*text.get(at)?).to_digit(16);
        match (text[place], digit(place + 1), digit(place + 2)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high << 4 | low) as u8);
                place += 3;
            }
            (byte, ..) => {
                bytes.push(byte);
                place += 1;
            }
        }
    }
    bytes
}

pub fn decoded(text: &str) -> String {
    String::from_utf8_lossy(&decoded_bytes(text)).into_owned()
}
