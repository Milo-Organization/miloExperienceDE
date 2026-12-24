//! What is behind everything: photos of nature, and "Shapes", big soft shapes
//! in the colors of the scheme.

use crate::picture::{self, Picture, jpeg, scale};
use alloc::vec::Vec;
use uno::color::Scheme;

#[path = "wallpaper/bouncing.rs"]
mod bouncing;
#[path = "wallpaper/seed.rs"]
mod seed;
#[path = "wallpaper/shapes.rs"]
mod shapes;

pub use bouncing::{Bouncing, direction};
// Nothing offers falling shapes yet.
#[allow(unused_imports)]
pub use bouncing::Motion;
pub use seed::seed_of;
pub use shapes::draw_shapes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wallpaper {
    Mountains,
    Aurora,
    Night,
    Dunes,
    Ocean,
    Shapes,
    /// Shapes that drift and bump around, see `Bouncing`.
    Bouncing,
}

impl Wallpaper {
    /// All of them, in the order that they are offered.
    pub const ALL: [Self; 7] = [
        Self::Mountains,
        Self::Aurora,
        Self::Night,
        Self::Dunes,
        Self::Ocean,
        Self::Shapes,
        Self::Bouncing,
    ];

    /// What people read.
    pub fn name(self) -> &'static str {
        match self {
            Self::Mountains => "Mountains",
            Self::Aurora => "Northern lights",
            Self::Night => "Night sky",
            Self::Dunes => "Dunes",
            Self::Ocean => "Ocean",
            Self::Shapes => "Shapes",
            Self::Bouncing => "Bouncing shapes",
        }
    }

    /// What stands in the settings file.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::Mountains => "mountains",
            Self::Aurora => "aurora",
            Self::Night => "night",
            Self::Dunes => "dunes",
            Self::Ocean => "ocean",
            Self::Shapes => "shapes",
            Self::Bouncing => "bouncing",
        }
    }

    pub fn from_short_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.short_name() == name)
    }

    /// The photo as it is stored, or nothing for one that gets drawn.
    pub fn file(self) -> Option<&'static [u8]> {
        Some(match self {
            Self::Mountains => include_bytes!("../wallpapers/mountains.jpg"),
            Self::Aurora => include_bytes!("../wallpapers/aurora.jpg"),
            Self::Night => include_bytes!("../wallpapers/night.jpg"),
            Self::Dunes => include_bytes!("../wallpapers/dunes.jpg"),
            Self::Ocean => include_bytes!("../wallpapers/ocean.jpg"),
            Self::Shapes | Self::Bouncing => return None,
        })
    }

    /// The wallpaper at the size of a screen. The scheme and `turn` only matter
    /// for the shapes. A photo takes a while, so keep what comes out. Bouncing
    /// gives the picture right after the start, for thumbnails.
    pub fn picture(
        self,
        width: u32,
        height: u32,
        scheme: &Scheme,
        turn: i32,
    ) -> Result<Picture, &'static str> {
        if let Some(file) = self.file() {
            let filled = scale::cover(&jpeg::decode(file)?, width, height);
            return if filled.pixels.is_empty() {
                Err("no memory for the wallpaper")
            } else {
                Ok(filled)
            };
        }
        let count = u64::from(width) * u64::from(height);
        if count > picture::MOST_PIXELS || width.max(height) > 32768 {
            return Err("the screen is too large");
        }
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count as usize)
            .map_err(|_| "no memory for the wallpaper")?;
        pixels.resize(count as usize, 0);
        let mut canvas = uno::drawing::Canvas::new(&mut pixels, width, height);
        if self == Self::Bouncing {
            Bouncing::new((width as i32, height as i32)).draw(&mut canvas, scheme);
        } else {
            draw_shapes(&mut canvas, scheme, turn);
        }
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }
}
