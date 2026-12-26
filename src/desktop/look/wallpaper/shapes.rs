//! The wallpaper "Shapes": big soft shapes scattered around the edges, with the
//! middle of the top left free for the clock.

use uno::color::Scheme;
use uno::drawing::{Canvas, mix};
use uno::shapes::Shape;

/// Which color of the scheme a shape has.
#[derive(Clone, Copy)]
pub(super) enum Paint {
    Primary,
    PrimaryContainer,
    Secondary,
    Tertiary,
}

struct Spot {
    /// The middle, in thousandths of the width and of the height.
    x: i32,
    y: i32,
    /// How wide, in thousandths of the shorter side.
    size: i32,
    shape: Shape,
    paint: Paint,
    /// Where it starts, and how fast it turns: in 1/4096 of a turn, and in
    /// 1/8 of the turn that the whole wallpaper has.
    angle: i32,
    speed: i32,
}

const fn spot(
    (x, y): (i32, i32),
    size: i32,
    shape: Shape,
    paint: Paint,
    (angle, speed): (i32, i32),
) -> Spot {
    Spot {
        x,
        y,
        size,
        shape,
        paint,
        angle,
        speed,
    }
}

/// The big ones sit in the corners and reach over the edges, smaller ones lead
/// the eye in between them, and the two strong ones are across from each other.
#[rustfmt::skip]
const SPOTS: [Spot; 9] = [
    spot((65, 150), 420, Shape::Cookie(9), Paint::PrimaryContainer, (0, 4)),
    spot((925, 90), 410, Shape::Flower(8), Paint::Tertiary, (170, -3)),
    spot((215, 665), 360, Shape::Clover, Paint::Secondary, (330, 5)),
    spot((80, 985), 420, Shape::Pentagon, Paint::Primary, (260, -2)),
    spot((810, 415), 270, Shape::Pentagon, Paint::PrimaryContainer, (610, 6)),
    spot((955, 800), 420, Shape::Cookie(12), Paint::Secondary, (90, -3)),
    spot((620, 935), 390, Shape::Flower(6), Paint::Tertiary, (200, 3)),
    spot((430, 610), 240, Shape::Cookie(7), Paint::Primary, (40, -5)),
    spot((262, 320), 220, Shape::Burst(10), Paint::Tertiary, (0, 7)),
];

/// The flat color behind the shapes.
pub(super) fn background(scheme: &Scheme) -> u32 {
    if scheme.is_dark {
        scheme.container_low
    } else {
        scheme.surface
    }
}

impl Paint {
    /// The color and how much of it, 0..=256.
    pub(super) fn color(self, scheme: &Scheme) -> (u32, u32) {
        match self {
            // The strong color is very bright on dark and very deep on light,
            // so it lets some of the background through.
            Self::Primary => (scheme.primary, if scheme.is_dark { 140 } else { 170 }),
            Self::PrimaryContainer => (scheme.primary_container, 256),
            // On light, the two containers look almost the same, so one gets a
            // bit of gray.
            Self::Secondary if !scheme.is_dark => {
                let gray = scheme.on_surface_quiet;
                (mix(scheme.secondary_container, gray, 36), 256)
            }
            Self::Secondary => (scheme.secondary_container, 256),
            Self::Tertiary => (scheme.tertiary_container, 256),
        }
    }
}

/// Draws all of `canvas` anew. `turn` moves the shapes on, in 1/4096 of a turn:
/// add a little to it now and then to let them turn slowly.
pub fn draw_shapes(canvas: &mut Canvas, scheme: &Scheme, turn: i32) {
    let area = canvas.area();
    canvas.fill(area, background(scheme));
    let shorter = i64::from(area.width.min(area.height));
    let part = |length: i32, share: i32| (i64::from(length) * i64::from(share) / 1000) as i32;
    for spot in &SPOTS {
        let (color, alpha) = spot.paint.color(scheme);
        let center = (part(area.width, spot.x), part(area.height, spot.y));
        let radius = (shorter * i64::from(spot.size) / 2000) as i32;
        let moved = (i64::from(turn) * i64::from(spot.speed) / 8).rem_euclid(4096) as i32;
        canvas.shape(center, radius, spot.shape, spot.angle + moved, color, alpha);
    }
}
