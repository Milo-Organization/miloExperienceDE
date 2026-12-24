//! Loads pages and pictures in threads, so that the window never waits.

use super::address::Address;
use super::build;
use super::fetch::{self, Answer};
use super::html;
use super::layout::WIDEST;
use super::page::{self, Page};
use super::pictures;
use crate::picture::Picture;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use uno::Error;
use uno::threads::{self, Thread};

/// Secure connections and pictures need more than threads usually have.
pub const STACK: usize = 1 << 20;

const PAGES: &str = "text/html,application/xhtml+xml,text/plain;q=0.9,image/jpeg;q=0.8,image/webp;q=0.8,\
                     image/png;q=0.8,*/*;q=0.5";

pub enum Content {
    Page(Page),
    Picture(Picture),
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
pub type PictureThread = Thread<Option<Picture>>;

pub fn page(address: Address, answer: Option<String>) -> Result<PageThread, Error> {
    threads::start_with_stack(STACK, move || match fetch::get(&address, answer, PAGES) {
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

pub fn picture(address: Address) -> Result<PictureThread, Error> {
    threads::start_with_stack(STACK, move || {
        let answer = fetch::get(&address, None, pictures::WANTED).ok()?;
        if answer.problem.is_some() {
            return None;
        }
        let picture = pictures::read(&answer.body.read_all().ok()?).ok()?;
        Some(pictures::shrink(picture, WIDEST)).filter(|picture| !picture.pixels.is_empty())
    })
}

/// What to do with an answer.
#[derive(PartialEq, Eq)]
enum Use {
    Page,
    Text,
    Picture,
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
    Ok(if is_large {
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
        (Use::Picture | Use::Save, Some(problem)) => return says(problem),
        (Use::Save, None) => return Ok(Content::File(Box::new(answer))),
        (Use::Picture, None) => {
            let picture = pictures::read(&answer.body.read_all()?);
            let picture = picture.map(|picture| pictures::shrink(picture, WIDEST));
            let picture = picture.map(Content::Picture);
            return picture.map_err(|problem| format!("cannot show this picture: {problem}"));
        }
        (what, problem) => {
            let text = html::to_text(&answer.body.read_all()?, &kind);
            let page = if what == Use::Page {
                build::read(&text, &address)
            } else {
                page::plain(&text)
            };
            match problem {
                Some(problem) if page.blocks.is_empty() => return says(problem),
                _ => page,
            }
        }
    };
    if page.blocks.is_empty() {
        return Err(
            "there is no text on this page, it needs programs that cannot run here".to_string(),
        );
    }
    Ok(Content::Page(page))
}
