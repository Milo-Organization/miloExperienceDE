//! Two channels often have much in common, and then only one of them has all of that.

use super::lines::{Lines, scale};
use super::side::{Frame, Side, Use};
use crate::sound::bits::Bits;
use alloc::vec::Vec;

/// For all bands of all groups: does the left side have the sum, and the right side the
/// difference?
pub struct Shared(Vec<bool>);

impl Shared {
    pub fn read(bits: &mut Bits, frame: &Frame) -> Result<Self, &'static str> {
        let kind = bits.take(2);
        let bands = 0..frame.count * frame.groups.len();
        Ok(Self(match kind {
            0 | 2 => bands.map(|_| kind == 2).collect(),
            1 => bands.map(|_| bits.is_set()).collect(),
            _ => return Err("a frame is damaged"),
        }))
    }
}

/// Makes the real left and right side.
pub fn split(
    shared: &Shared,
    left_side: &Side,
    right_side: &Side,
    left: &mut Lines,
    right: &mut Lines,
) {
    for (band, start, end) in right_side.frame.parts() {
        let lines = left[start..end].iter_mut().zip(&mut right[start..end]);
        let is_shared = shared.0[band];
        match (left_side.uses[band], right_side.uses[band]) {
            (_, Use::Same { is_turned }) => {
                let factor = -right_side.factors[band];
                let sign = if is_turned == is_shared { 1 } else { -1 };
                for (left, right) in lines {
                    let size = scale(left.unsigned_abs().into(), factor, 0);
                    *right = size * left.signum() * sign;
                }
            }
            (Use::Noise, _) | (_, Use::Noise) => {}
            _ if is_shared => {
                for (left, right) in lines {
                    let limit = |value: i32| value.clamp(-(1 << 30), 1 << 30);
                    let (sum, difference) = (*left + *right, *left - *right);
                    (*left, *right) = (limit(sum), limit(difference));
                }
            }
            _ => {}
        }
    }
}
