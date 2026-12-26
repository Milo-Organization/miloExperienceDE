//! What can be behind a box: colors, pictures and shadows.

use crate::css::color::{Color, Paint};
use crate::css::values::{Length, ZERO};
use alloc::sync::Arc;
use alloc::vec::Vec;

#[derive(Clone, PartialEq, Debug)]
pub enum Image {
    /// An address, which is relative to the one of the style sheet. That has been
    /// put in already.
    Address(Arc<str>),
    Gradient(Arc<Gradient>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Gradient {
    pub shape: GradientShape,
    /// Colors, and where they are. Those without a place are in the middle.
    pub stops: Vec<(Color, Option<Length>)>,
    pub repeats: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum GradientShape {
    /// The direction in degrees, where zero is up.
    Line(f32),
    /// To a corner: right or left, and down or up.
    Corner(bool, bool),
    /// From a middle to the outside.
    Circle {
        middle: (Length, Length),
        is_round: bool,
        reach: Reach,
    },
    /// Around a middle, starting at an angle.
    Turn((Length, Length), f32),
}

/// How far a round gradient goes.
#[derive(Clone, PartialEq, Debug)]
pub enum Reach {
    NearSide,
    NearCorner,
    FarSide,
    FarCorner,
    Exact(Length, Length),
}

#[derive(Clone, PartialEq, Debug)]
pub enum BackSize {
    Natural,
    Cover,
    Contain,
    Exact(Length, Length),
}

/// One picture behind an element.
#[derive(Clone, PartialEq, Debug)]
pub struct Back {
    pub image: Option<Image>,
    pub x: Length,
    pub y: Length,
    pub size: BackSize,
    pub repeats: (bool, bool),
}

impl Default for Back {
    fn default() -> Self {
        Self {
            image: None,
            x: ZERO,
            y: ZERO,
            size: BackSize::Natural,
            repeats: (true, true),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shadow {
    pub x: i32,
    pub y: i32,
    pub blur: i32,
    pub spread: i32,
    pub paint: Paint,
    pub is_inside: bool,
}
