//! Pictures on pages: JPEG, PNG, WebP and SVG.

pub mod drawing;
mod path;
mod scale;
pub mod store;
mod webp;

use crate::picture::{filled, jpeg};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use drawing::Drawing;
use uno::png;

/// The kinds that `read` knows.
pub const KINDS: [&str; 5] = [
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/webp",
    "image/svg",
];
/// What we ask servers for.
pub const WANTED: &str = "image/webp,image/svg+xml,image/jpeg,image/png;q=0.9";
/// Larger ones would need too much memory.
const MOST_PIXELS: usize = 16 << 20;
/// Pictures get smaller if one side is longer than this.
const LONGEST: i32 = 2000;
/// The share of pixels that hide everything behind them.
pub const SOLID: u32 = 0xFF00_0000;

/// Pixels, whose top byte says how solid they are.
#[derive(Clone, Default)]
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
    /// Nothing behind it can be seen.
    pub is_solid: bool,
}

impl Picture {
    pub fn new(width: usize, height: usize, pixels: Vec<u32>) -> Self {
        Self {
            width: width as i32,
            height: height as i32,
            is_solid: pixels.iter().all(|pixel| *pixel >= SOLID),
            pixels,
        }
    }

    /// One where everything can be seen through.
    pub fn empty(width: i32, height: i32) -> Option<Self> {
        let count = usize::try_from(width).ok()? * usize::try_from(height).ok()?;
        if count == 0 || count > MOST_PIXELS {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels: filled(0, count).ok()?,
            is_solid: false,
        })
    }

    pub fn resized(&self, width: i32, height: i32) -> Option<Self> {
        scale::resize(self, width, height)
    }
}

/// A picture as it comes, before it has the size of its place.
pub enum Source {
    Pixels(Picture),
    Drawing(Box<Drawing>),
}

impl Source {
    /// The size that it has if nobody says anything else.
    pub fn size(&self) -> (i32, i32) {
        match self {
            Self::Pixels(picture) => (picture.width, picture.height),
            Self::Drawing(drawing) => drawing.size(),
        }
    }

    pub fn fitted(&self, width: i32, height: i32) -> Option<Picture> {
        match self {
            Self::Pixels(picture) => picture.resized(width, height),
            Self::Drawing(drawing) => drawing.draw(width, height, 0.0),
        }
    }
}

pub fn read(data: &[u8]) -> Result<Source, &'static str> {
    let picture = if data.starts_with(b"\xFF\xD8") {
        let photo = jpeg::decode(data)?;
        let mut pixels = photo.pixels;
        pixels.iter_mut().for_each(|pixel| *pixel |= SOLID);
        Picture::new(photo.width as usize, photo.height as usize, pixels)
    } else if webp::is_webp(data) {
        webp::decode(data)?
    } else if is_drawing(data) {
        let drawing = Drawing::read(&String::from_utf8_lossy(data));
        return Ok(Source::Drawing(Box::new(drawing.ok_or("it is empty")?)));
    } else {
        read_png(data)?
    };
    Ok(Source::Pixels(shrink(picture)))
}

fn is_drawing(data: &[u8]) -> bool {
    let start = &data[..data.len().min(2000)];
    start.windows(4).any(|part| part == b"<svg")
}

fn read_png(data: &[u8]) -> Result<Picture, &'static str> {
    let file = png::Picture::new(data)?;
    let count = file.width * file.height;
    if count > MOST_PIXELS {
        return Err("it is too large");
    }
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(count)
        .map_err(|_| "not enough memory")?;
    let mut workspace = Box::new(png::Workspace::new());
    file.read(&mut workspace, |row| {
        pixels.extend(
            row.iter()
                .map(|&[red, green, blue, solid]| u32::from_be_bytes([solid, red, green, blue])),
        );
    })?;
    Ok(Picture::new(file.width, file.height, pixels))
}

/// Makes a picture smaller if no page needs it that large, to save memory.
fn shrink(picture: Picture) -> Picture {
    let longest = picture.width.max(picture.height);
    if longest <= LONGEST {
        return picture;
    }
    let part = |size: i32| (i64::from(size) * i64::from(LONGEST) / i64::from(longest)) as i32;
    let size = (part(picture.width).max(1), part(picture.height).max(1));
    picture.resized(size.0, size.1).unwrap_or(picture)
}
