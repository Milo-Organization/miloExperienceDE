//! How text looks.

use super::{Mark, Named};
use crate::css::color::{BLACK, Color, Paint};
use crate::css::values::{Length, ZERO};
use alloc::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
    Left,
    Right,
    /// Boxes are in the middle, too, and not only text.
    Everything,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum LineHeight {
    #[default]
    Normal,
    /// Times the size of the text.
    Times(f32),
    Pixels(f32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WhiteSpace {
    /// Several spaces are one.
    pub joins: bool,
    /// Lines end where the text has a new line.
    pub keeps_lines: bool,
    /// Lines end where there is no more room.
    pub wraps: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Transform {
    #[default]
    None,
    Upper,
    Lower,
    Words,
}

/// Lines under, over and through text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Lines {
    pub under: bool,
    pub over: bool,
    pub through: bool,
    pub paint: Option<Color>,
}

/// Everything that text has, and that goes on to what is in an element.
#[derive(Clone, Debug)]
pub struct TextStyle {
    pub color: Color,
    pub size: f32,
    pub weight: u16,
    pub is_slanted: bool,
    pub is_mono: bool,
    /// Its letters are small pictures, which this browser does not have.
    pub is_icons: bool,
    pub line_height: LineHeight,
    pub spacing: f32,
    pub align: TextAlign,
    pub is_right_to_left: bool,
    pub indent: Length,
    pub white_space: WhiteSpace,
    /// Long words can end anywhere.
    pub breaks_words: bool,
    pub transform: Transform,
    pub mark: Mark,
    pub mark_inside: bool,
    pub is_visible: bool,
    pub takes_clicks: bool,
    /// Can someone mark it to copy it?
    pub can_mark: bool,
    pub is_dark: bool,
    pub joins_borders: bool,
    pub border_spacing: (f32, f32),
    pub lines: Lines,
    /// For drawings.
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub stroke_width: f32,
    pub named: Option<Arc<Named>>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color: BLACK,
            size: 16.0,
            weight: 400,
            is_slanted: false,
            is_mono: false,
            is_icons: false,
            line_height: LineHeight::Normal,
            spacing: 0.0,
            align: TextAlign::Start,
            is_right_to_left: false,
            indent: ZERO,
            white_space: WhiteSpace {
                joins: true,
                keeps_lines: false,
                wraps: true,
            },
            breaks_words: false,
            transform: Transform::None,
            mark: Mark::Disc,
            mark_inside: false,
            is_visible: true,
            takes_clicks: true,
            can_mark: true,
            is_dark: false,
            joins_borders: false,
            border_spacing: (0.0, 0.0),
            lines: Lines::default(),
            fill: Some(Paint::Color(BLACK)),
            stroke: None,
            stroke_width: 1.0,
            named: None,
        }
    }
}

impl TextStyle {
    pub fn font(&self) -> uno::text::Style {
        use uno::text::{Font, Style};
        let size = crate::css::math::round(self.size).clamp(1, 400);
        let font = match (self.is_mono, self.weight, self.is_slanted) {
            (true, 600.., _) => Font::MonoBold,
            (true, _, _) => Font::Mono,
            (false, 600.., false) => Font::Bold,
            (false, 500.., false) => Font::Medium,
            (false, _, false) => Font::Regular,
            (false, 600.., true) => Font::BoldSlanted,
            (false, _, true) => Font::Slanted,
        };
        Style::new(font, size)
    }

    /// The height of a line in pixels.
    pub fn line(&self) -> i32 {
        crate::css::math::round(self.line_exact()).max(0)
    }

    pub fn line_exact(&self) -> f32 {
        match self.line_height {
            LineHeight::Normal => self.font().line_height() as f32,
            LineHeight::Times(factor) => factor * self.size,
            LineHeight::Pixels(pixels) => pixels,
        }
    }
}
