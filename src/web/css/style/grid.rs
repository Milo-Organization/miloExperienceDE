//! Rows and columns that a page asks for.

use crate::css::values::Length;
use crate::pages::tree::Atom;
use alloc::vec::Vec;

/// How wide a column of a grid is, or how high a row.
#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    pub least: TrackSize,
    pub most: TrackSize,
}

#[derive(Clone, PartialEq, Debug)]
pub enum TrackSize {
    Length(Length),
    /// A share of what is left.
    Share(f32),
}

/// The columns or rows of a grid, as they are written.
#[derive(Clone, PartialEq, Debug)]
pub enum Tracks {
    One(Track),
    /// Names of the line that comes next.
    Names(Vec<Atom>),
    /// As often as there is room for them. Empty ones can go away.
    Repeat(Vec<Tracks>, bool),
}

/// Where a line of a grid is.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum GridLine {
    #[default]
    Auto,
    Number(i32),
    /// So many further than the other line.
    Span(i32),
    /// The line with a name, or the start or end of an area. The second name is
    /// the one with "-start" or "-end". The number is which of several lines.
    Name(Atom, Atom, i32),
}

/// What only grids need.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct GridStyle {
    pub columns: Vec<Tracks>,
    pub rows: Vec<Tracks>,
    /// The name of the area at each place, row after row. Zero is none.
    pub areas: Vec<Vec<Atom>>,
    pub auto_columns: Vec<Track>,
    pub auto_rows: Vec<Track>,
    /// New things go below each other and not next to each other.
    pub goes_down: bool,
    pub is_dense: bool,
}
