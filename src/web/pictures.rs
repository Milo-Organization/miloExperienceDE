//! Pictures on pages: JPEG, PNG and WebP.

use super::webp;
use crate::picture::{Picture, jpeg, scale};
use alloc::boxed::Box;
use alloc::vec::Vec;
use uno::png;

/// What we ask servers for.
/// The kinds that `read` knows.
pub const KINDS: [&str; 4] = ["image/jpeg", "image/jpg", "image/png", "image/webp"];

pub const WANTED: &str = "image/webp,image/jpeg,image/png;q=0.9";
/// Larger ones would need too much memory.
const MOST_PIXELS: usize = 16 << 20;

/// Reads a picture. Parts of it that nobody would see through become white,
/// because most pages expect that behind them.
pub fn read(data: &[u8]) -> Result<Picture, &'static str> {
    if data.starts_with(b"\xFF\xD8") {
        return jpeg::decode(data);
    }
    if webp::is_webp(data) {
        return webp::decode(data);
    }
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
        pixels.extend(row.iter().map(|&[red, green, blue, solid]| {
            let on_white = |part: u8| {
                let solid = u32::from(solid);
                (u32::from(part) * solid + 255 * (255 - solid) + 127) / 255
            };
            on_white(red) << 16 | on_white(green) << 8 | on_white(blue)
        }));
    })?;
    Ok(Picture {
        width: file.width as u32,
        height: file.height as u32,
        pixels,
    })
}

/// Makes a picture as large as its place.
pub fn resize(picture: &Picture, width: i32, height: i32) -> Picture {
    scale::cover(picture, width.max(1) as u32, height.max(1) as u32)
}

/// Makes a picture smaller if it is wider than any page, to save memory.
pub fn shrink(picture: Picture, widest: i32) -> Picture {
    let (width, height) = (picture.width as i32, picture.height as i32);
    if width <= widest {
        return picture;
    }
    let height = i64::from(height) * i64::from(widest) / i64::from(width);
    resize(&picture, widest, height as i32)
}
