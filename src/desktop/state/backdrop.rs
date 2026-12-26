//! The wallpaper at the size of the screen.

use crate::look::wallpaper::{Bouncing, Wallpaper, draw_shapes, seed_of};
use crate::panels::choices::Choices;
use crate::picture::Picture;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};

/// When a picture has nothing to make colors from.
const PLAIN_SEED: u32 = 0x0067_50A4;

pub struct Backdrop {
    picture: Picture,
    pub is_shapes: bool,
    /// The wallpaper that moves, if that is the chosen one.
    pub live: Option<Bouncing>,
    /// The color for all others.
    pub seed: u32,
    /// How far the shapes have turned.
    pub turn: i32,
    pub problem: Option<&'static str>,
    size: (i32, i32),
}

impl Backdrop {
    pub fn load(choices: &Choices, size: (i32, i32)) -> Self {
        let which = Wallpaper::from_short_name(&choices.wallpaper).unwrap_or(Wallpaper::Aurora);
        let mut problem = None;
        let mut seed = PLAIN_SEED;
        let mut picture = Picture::default();
        if !matches!(which, Wallpaper::Shapes | Wallpaper::Bouncing) {
            let scheme = Scheme::default();
            match which.picture(size.0 as u32, size.1 as u32, &scheme, 0) {
                Ok(loaded) => {
                    seed = seed_of(&loaded);
                    picture = loaded;
                }
                Err(error) => problem = Some(error),
            }
        }
        Self {
            picture,
            is_shapes: which == Wallpaper::Shapes,
            live: (which == Wallpaper::Bouncing).then(|| Bouncing::new(size)),
            seed,
            turn: 0,
            problem,
            size,
        }
    }

    /// Draws the shapes anew, in the colors of a scheme.
    pub fn redraw_shapes(&mut self, scheme: &Scheme) {
        if !self.is_shapes {
            return;
        }
        let (width, height) = (self.size.0 as u32, self.size.1 as u32);
        if self.picture.pixels.len() != width as usize * height as usize {
            match Wallpaper::Shapes.picture(width, height, scheme, self.turn) {
                Ok(picture) => self.picture = picture,
                Err(error) => self.problem = Some(error),
            }
        } else {
            let mut canvas = Canvas::new(&mut self.picture.pixels, width, height);
            draw_shapes(&mut canvas, scheme, self.turn);
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, scheme: &Scheme) {
        if let Some(live) = &self.live {
            live.draw(canvas, scheme);
            return;
        }
        let screen = Area::new(0, 0, self.size.0, self.size.1);
        if self.picture.pixels.is_empty() {
            canvas.fade(screen, 0x0012_2A3F, 0x002F_6673);
        } else {
            canvas.copy(screen, &self.picture.pixels, self.size.0 as usize);
        }
    }
}
