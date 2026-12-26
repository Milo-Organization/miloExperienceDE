//! Style sheets: how a page wants to look.

mod apply;
mod backs;
pub mod cascade;
pub mod color;
mod grid;
mod hints;
pub mod math;
pub mod media;
pub mod names;
pub mod select;
pub mod sheet;
pub mod style;
pub mod token;
pub mod values;

/// How pages look that say nothing about it.
pub const DEFAULT: &str = include_str!("default.css");
/// For very old pages, too.
pub const QUIRKS: &str = include_str!("quirks.css");
/// For pages without any styles of their own, which would be hard to read.
pub const BARE: &str = include_str!("bare.css");
