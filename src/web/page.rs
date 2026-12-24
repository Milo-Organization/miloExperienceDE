//! What is on a page: headings, text, lists, links and pictures, from top to
//! bottom. Colors and places that the page wants for them are left out.

use super::address::Address;
use super::form::{Field, Form};
use alloc::string::String;
use alloc::vec::Vec;

/// Text that looks the same everywhere.
pub struct Span {
    pub text: String,
    pub is_bold: bool,
    pub is_mono: bool,
    /// A place in `Page::links`.
    pub link: Option<usize>,
    /// A place in `Page::fields`. There is no text then.
    pub field: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Zero for ordinary text, or the level of a heading.
    Text(u8),
    /// Text that has its own lines.
    Lines,
    Rule,
    /// A place in `Page::pictures`.
    Picture(usize),
}

pub struct Block {
    pub kind: Kind,
    /// How many lists and quotes this is in.
    pub indent: i32,
    /// What is before the first line of an entry in a list.
    pub mark: String,
    pub spans: Vec<Span>,
    /// There is more room above it.
    pub has_gap: bool,
}

pub struct PictureLink {
    pub address: Address,
    /// The text for people who cannot see it.
    pub text: String,
    /// The size that the page says, or zero.
    pub width: i32,
    pub height: i32,
    pub link: Option<usize>,
}

#[derive(Default)]
pub struct Page {
    pub title: String,
    pub blocks: Vec<Block>,
    pub links: Vec<Address>,
    pub pictures: Vec<PictureLink>,
    pub forms: Vec<Form>,
    pub fields: Vec<Field>,
    /// Names of places, and the blocks where they are.
    pub parts: Vec<(String, usize)>,
    /// The block where the main part starts, after menus and the like.
    pub main: Option<usize>,
}

/// Shows text that is not HTML as it is.
pub fn plain(text: &str) -> Page {
    let mut page = Page::default();
    // One block for each line, so that a long text does not need one large one.
    for line in text.lines() {
        page.blocks.push(Block {
            kind: Kind::Lines,
            indent: 0,
            mark: String::new(),
            spans: Vec::from([Span {
                text: line.replace('\t', "    "),
                is_bold: false,
                is_mono: true,
                link: None,
                field: None,
            }]),
            has_gap: false,
        });
    }
    page
}
