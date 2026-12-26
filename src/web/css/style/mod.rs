//! How one element looks, after all rules for it.

mod backs;
mod grid;
mod text;
pub use backs::{Back, BackSize, Gradient, GradientShape, Image, Reach, Shadow};
pub use grid::{GridLine, GridStyle, Track, TrackSize, Tracks};
pub use text::{LineHeight, Lines, TextAlign, TextStyle, Transform, WhiteSpace};

use super::color::{NOTHING, Paint};
use super::token::Token;
use super::values::{Length, ZERO};
use crate::pages::tree::Atom;
use alloc::sync::Arc;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Display {
    None,
    /// Only what is in it is there.
    Contents,
    #[default]
    Inline,
    InlineBlock,
    Block,
    /// A block that keeps everything floating inside.
    FlowRoot,
    ListItem,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    InlineTable,
    /// A group of rows.
    Rows,
    Row,
    Cell,
    Caption,
    /// Columns of a table, which have nothing in them.
    Columns,
}

impl Display {
    /// Is it in a line of text?
    pub fn is_inline(self) -> bool {
        matches!(
            self,
            Self::Inline
                | Self::InlineBlock
                | Self::InlineFlex
                | Self::InlineGrid
                | Self::InlineTable
        )
    }

    /// What it becomes outside of lines.
    pub fn as_block(self) -> Self {
        match self {
            Self::Inline | Self::InlineBlock => Self::Block,
            Self::InlineFlex => Self::Flex,
            Self::InlineGrid => Self::Grid,
            Self::InlineTable => Self::Table,
            Self::Rows | Self::Row | Self::Cell | Self::Caption => Self::Block,
            other => other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Position {
    #[default]
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side {
    #[default]
    None,
    Left,
    Right,
    /// Only for what comes after floating things.
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    /// Someone can scroll it.
    Scroll,
}

/// Where something goes in its room, both along and across lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    /// Whatever is usual.
    #[default]
    Normal,
    Start,
    End,
    Center,
    Stretch,
    Baseline,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
    /// How far up.
    Raised(Length),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mark {
    None,
    #[default]
    Disc,
    Circle,
    Square,
    Numbers,
    Letters,
    BigLetters,
    Roman,
    BigRoman,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LineStyle {
    #[default]
    None,
    Solid,
    Dashed,
    Dotted,
    Double,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Border {
    pub width: f32,
    pub style: LineStyle,
    pub paint: Paint,
}

impl Border {
    /// How wide it is in the end.
    pub fn size(&self) -> i32 {
        if self.style == LineStyle::None || self.width <= 0.0 {
            0
        } else {
            (super::math::floor(self.width)).max(1)
        }
    }
}

/// A part of what is written before or after an element.
#[derive(Clone, PartialEq, Debug)]
pub enum Generated {
    Text(Arc<str>),
    Attribute(Atom),
    Image(Image),
    Counter(Atom),
}

/// Values that rules have given a name, as in "--color: red". Each element only has
/// its own, and asks the one around it for the others.
#[derive(Debug)]
pub struct Named {
    pub own: Vec<(Atom, Arc<[Token]>)>,
    pub around: Option<Arc<Named>>,
}

impl Named {
    pub fn get(&self, name: Atom) -> Option<&Arc<[Token]>> {
        let mut here = Some(self);
        while let Some(named) = here {
            if let Ok(place) = named.own.binary_search_by_key(&name, |(name, _)| *name) {
                return Some(&named.own[place].1);
            }
            here = named.around.as_deref();
        }
        None
    }
}

#[derive(Clone, Debug)]
pub struct Style {
    pub text: TextStyle,
    pub display: Display,
    pub position: Position,
    pub float: Side,
    pub clear: Side,
    pub width: Length,
    pub height: Length,
    pub least: (Length, Length),
    /// `Auto` means that there is no limit.
    pub most: (Length, Length),
    /// Top, right, bottom and left, as everywhere.
    pub margin: [Length; 4],
    pub padding: [Length; 4],
    pub inset: [Length; 4],
    pub border: [Border; 4],
    /// Top left, top right, bottom right and bottom left.
    pub radius: [Length; 4],
    /// The size is the one with the border.
    pub is_border_box: bool,
    pub back_color: Paint,
    pub backs: Vec<Back>,
    pub shadows: Vec<Shadow>,
    /// Does everything behind this look blurred?
    pub blurs_behind: bool,
    pub opacity: f32,
    pub overflow: (Overflow, Overflow),
    pub z: Option<i32>,
    pub vertical_align: VerticalAlign,
    pub flex_column: bool,
    pub flex_reverse: bool,
    pub flex_wrap: bool,
    pub wrap_reverse: bool,
    pub grow: f32,
    pub shrink: f32,
    /// How large something is before it grows. `Auto` means its usual size.
    pub basis: Length,
    pub order: i32,
    pub gap: (Length, Length),
    pub justify_content: Align,
    pub align_content: Align,
    pub align_items: Align,
    pub align_self: Align,
    pub justify_items: Align,
    pub justify_self: Align,
    pub grid: Option<Arc<GridStyle>>,
    /// Row start, column start, row end and column end.
    pub lines: [GridLine; 4],
    pub fit: Fit,
    pub fit_place: (Length, Length),
    pub aspect: Option<f32>,
    pub moved: (Length, Length),
    /// It was made so small or turned so far that nobody sees it.
    pub is_gone: bool,
    /// How large it is, across and down.
    pub scale: (f32, f32),
    /// The place that stays where it is meanwhile.
    pub origin: (Length, Length),
    /// Degrees that a drawing is turned.
    pub turn: f32,
    pub has_dots: bool,
    /// Text ends after so many lines.
    pub most_lines: Option<i32>,
    pub content: Option<Vec<Generated>>,
    pub has_own_look: bool,
    pub columns: Option<(i32, f32)>,
    pub is_fixed_table: bool,
    /// Only the parts where this picture is are there.
    pub mask: Option<Image>,
    /// The background is only in the letters.
    pub is_back_in_text: bool,
    /// The name of a movement, and whether it stays as it is at the end.
    pub animation: (Atom, bool),
}

/// How a picture fills its place.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Fit {
    #[default]
    Fill,
    Contain,
    Cover,
    /// In its own size.
    None,
}

impl Default for Style {
    fn default() -> Self {
        Self::within(&TextStyle::default())
    }
}

const NO_BORDER: Border = Border {
    width: 3.0,
    style: LineStyle::None,
    paint: Paint::Text,
};

impl Style {
    /// The style of something new in an element whose text looks like this.
    pub fn within(text: &TextStyle) -> Self {
        Self {
            text: text.clone(),
            display: Display::Inline,
            position: Position::Static,
            float: Side::None,
            clear: Side::None,
            width: Length::Auto,
            height: Length::Auto,
            least: (Length::Auto, Length::Auto),
            most: (Length::Auto, Length::Auto),
            margin: [ZERO; 4],
            padding: [ZERO; 4],
            inset: [const { Length::Auto }; 4],
            border: [NO_BORDER; 4],
            radius: [ZERO; 4],
            is_border_box: false,
            back_color: Paint::Color(NOTHING),
            backs: Vec::new(),
            shadows: Vec::new(),
            blurs_behind: false,
            opacity: 1.0,
            overflow: (Overflow::Visible, Overflow::Visible),
            z: None,
            vertical_align: VerticalAlign::Baseline,
            flex_column: false,
            flex_reverse: false,
            flex_wrap: false,
            wrap_reverse: false,
            grow: 0.0,
            shrink: 1.0,
            basis: Length::Auto,
            order: 0,
            gap: (ZERO, ZERO),
            justify_content: Align::Normal,
            align_content: Align::Normal,
            align_items: Align::Normal,
            align_self: Align::Normal,
            justify_items: Align::Normal,
            justify_self: Align::Normal,
            grid: None,
            lines: [const { GridLine::Auto }; 4],
            fit: Fit::Fill,
            fit_place: (Length::Sum(0.0, 50.0), Length::Sum(0.0, 50.0)),
            aspect: None,
            moved: (ZERO, ZERO),
            is_gone: false,
            scale: (1.0, 1.0),
            origin: (Length::Sum(0.0, 50.0), Length::Sum(0.0, 50.0)),
            turn: 0.0,
            has_dots: false,
            most_lines: None,
            content: None,
            has_own_look: true,
            columns: None,
            is_fixed_table: false,
            mask: None,
            is_back_in_text: false,
            animation: (0, false),
        }
    }

    /// Is it taken out of the lines and blocks around it?
    pub fn is_loose(&self) -> bool {
        matches!(self.position, Position::Absolute | Position::Fixed)
    }

    /// Do things with "absolute" inside count from here?
    pub fn holds_loose(&self) -> bool {
        self.position != Position::Static || self.is_moved()
    }

    pub fn is_moved(&self) -> bool {
        self.moved != (ZERO, ZERO) || self.scale != (1.0, 1.0)
    }

    pub fn is_clipped(&self) -> bool {
        self.overflow != (Overflow::Visible, Overflow::Visible)
    }
}
