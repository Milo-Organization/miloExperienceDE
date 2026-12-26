//! What the pointer does to the shapes: poke them, or hold one and fling it.

use super::math::{self, ONE};
use super::physics::FASTEST;
use super::{Bouncing, Hold, Motion};

/// A place on the screen in 1/256 pixels, however far away.
fn place(x: i32, y: i32) -> (i64, i64) {
    let limit = |v: i32| i64::from(v.clamp(-32768, 32768)) * 256;
    (limit(x), limit(y))
}

impl Bouncing {
    /// Which shape is at a place, the one on top first.
    fn at(&self, (x, y): (i64, i64)) -> Option<usize> {
        (0..self.floaters.len()).rev().find(|&i| {
            let floater = &self.floaters[i];
            let (dx, dy) = (x - floater.x, y - floater.y);
            let distance = math::length(dx, dy);
            distance == 0 || distance < floater.extent((dx * ONE / distance, dy * ONE / distance))
        })
    }

    /// A click on the wallpaper pushes the shapes near it away.
    pub fn poke(&mut self, x: i32, y: i32) {
        let at = place(x, y);
        let inside = self.at(at);
        let reach = 220 * self.scale / 256;
        for (i, floater) in self.floaters.iter_mut().enumerate() {
            let (dx, dy) = (floater.x - at.0, floater.y - at.1);
            let distance = math::length(dx, dy).max(256);
            if distance > reach {
                continue;
            }
            let near = (reach - distance) * ONE / reach;
            let mut force = 900 * self.scale / 256 * near / ONE;
            if floater.is_quick {
                force = force * 14 / 10;
            }
            let away = (dx * ONE / distance, dy * ONE / distance);
            floater.speed_x += away.0 * force / ONE;
            floater.speed_y += away.1 * force / ONE;
            floater.spin += dx.signum() * math::degrees(135 * near / ONE);
            if inside == Some(i) {
                floater.hit(away, ONE);
            }
        }
    }

    /// Takes hold of the shape at a place, and says whether there is one.
    /// `drag` works either way: without a hold, it shoves what it passes.
    pub fn grab(&mut self, x: i32, y: i32) -> bool {
        let pointer = place(x, y);
        let which = self.at(pointer);
        let mut offset = (0, 0);
        if let Some(i) = which {
            let floater = &mut self.floaters[i];
            offset = (floater.x - pointer.0, floater.y - pointer.1);
            (floater.speed_x, floater.speed_y) = (0, 0);
            floater.hit((0, ONE), ONE / 2);
        }
        self.hold = Some(Hold {
            which,
            pointer,
            offset,
        });
        which.is_some()
    }

    /// The pointer moved, `milliseconds` after the last time.
    pub fn drag(&mut self, x: i32, y: i32, milliseconds: u32) {
        let Some(mut hold) = self.hold else {
            return;
        };
        let pointer = place(x, y);
        let (moved_x, moved_y) = (pointer.0 - hold.pointer.0, pointer.1 - hold.pointer.1);
        hold.pointer = pointer;
        self.hold = Some(hold);
        let time = i64::from(milliseconds.clamp(4, 100));
        let fastest = FASTEST * self.scale / 256;
        let (width, height) = (
            i64::from(self.screen.0) * 256,
            i64::from(self.screen.1) * 256,
        );
        if let Some(i) = hold.which {
            let floater = &mut self.floaters[i];
            floater.x = (pointer.0 + hold.offset.0).clamp(0, width);
            floater.y = (pointer.1 + hold.offset.1).clamp(0, height);
            // Half of the new speed and half of the old, so that one shaky
            // moment does not decide where it flies.
            let smooth =
                |old: i64, moved: i64| ((old + moved * 1000 / time) / 2).clamp(-fastest, fastest);
            floater.speed_x = smooth(floater.speed_x, moved_x);
            floater.speed_y = smooth(floater.speed_y, moved_y);
            return;
        }
        let distance = math::length(moved_x, moved_y);
        let Some(i) = self.at(pointer).filter(|_| distance > 0) else {
            return;
        };
        let floater = &mut self.floaters[i];
        let shove = |moved: i64| (moved * 1000 / time / 4).clamp(-fastest / 2, fastest / 2);
        floater.speed_x += shove(moved_x);
        floater.speed_y += shove(moved_y);
        floater.spin += math::degrees((moved_x / 256).clamp(-60, 60) * 2);
        floater.hit(
            (moved_x * ONE / distance, moved_y * ONE / distance),
            ONE * 7 / 10,
        );
    }

    /// Lets go: what was held flies on, and eases back to its own pace.
    pub fn let_go(&mut self) {
        self.hold = None;
        if self.motion == Motion::Float {
            for floater in &mut self.floaters {
                if floater.speed_x == 0 && floater.speed_y == 0 {
                    floater.speed_y = -floater.cruise;
                }
            }
        }
    }
}
