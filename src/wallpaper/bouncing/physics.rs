//! One small step of time: moving, walls, bumps, spin, jelly, and easing back
//! to the cruising speed.

use super::math::{self, ONE};
use super::{Bouncing, Floater, Motion};

/// The spring of the jelly: about two wobbles a second, fading over one.
const STIFFNESS: i64 = 180;
const DAMPING: i64 = 6;
/// How much of the speed a bump keeps, in percent.
const KEPT: i64 = 195; // 1 + 0.95
/// No shape gets faster than this, in pixels of a phone a second.
pub const FASTEST: i64 = 1400;

/// The area in pixels, more or less: how heavy a shape is.
pub fn mass(floater: &Floater) -> i64 {
    let squares: i64 = (0..32)
        .map(|i| {
            let reach = i64::from(floater.shape.reach(i * 128));
            reach * reach / ONE
        })
        .sum();
    let radius = floater.radius >> 8;
    (radius * radius * squares / (32 * ONE)).max(1)
}

impl Floater {
    /// Squishes it along a direction.
    pub(super) fn hit(&mut self, direction: (i64, i64), amount: i64) {
        self.bump = direction;
        self.squash = self.squash.max(amount.min(ONE));
        self.squash_speed = 0;
    }

    /// How far the outline reaches from the middle towards a direction, as it
    /// is drawn: turned and squished.
    pub(super) fn extent(&self, (x, y): (i64, i64)) -> i64 {
        let local = math::angle(x, y) - (self.angle / 256) as i32;
        let reach = self.radius * i64::from(self.shape.reach(local)) / ONE;
        let (along, across) = self.stretch();
        let cosine = (x * self.bump.0 + y * self.bump.1) / ONE;
        let sine = (y * self.bump.0 - x * self.bump.1) / ONE;
        reach * math::length(along * cosine / ONE, across * sine / ONE) / ONE
    }

    fn settle(&mut self, time: i64) {
        // Spin settles down over time, to 10 or 90 degrees a second.
        let rest = math::degrees(if self.is_quick { 90 } else { 10 });
        if self.spin.abs() > rest {
            let target = rest * self.spin.signum();
            self.spin -= (self.spin - target) * 8 * time / 10_000;
        }
        self.spin = self.spin.clamp(-math::degrees(720), math::degrees(720));
        // Jelly: a lightly damped spring, so a squish turns into a stretch and
        // wobbles out.
        let pull = -STIFFNESS * self.squash - DAMPING * self.squash_speed;
        self.squash_speed += pull * time / 1000;
        self.squash = (self.squash + self.squash_speed * time / 1000).clamp(-ONE, ONE);
    }
}

impl Bouncing {
    /// `time` is in milliseconds, at most 8.
    pub(super) fn advance(&mut self, time: i64) {
        let falls = self.motion == Motion::Bounce;
        let width = i64::from(self.screen.0) * 256;
        let height = i64::from(self.screen.1) * 256;
        // The height of the screen in about a second of falling.
        let gravity = height * 22 / 10;
        let fastest = FASTEST * self.scale / 256;
        let held = self.hold.and_then(|hold| hold.which);
        for i in 0..self.floaters.len() {
            let floater = &mut self.floaters[i];
            floater.settle(time);
            floater.angle = (floater.angle + floater.spin * time / 1000).rem_euclid(4096 * 256);
            if held == Some(i) {
                continue;
            }
            if falls {
                floater.speed_y += gravity * time / 1000;
            }
            floater.x += floater.speed_x * time / 1000;
            floater.y += floater.speed_y * time / 1000;

            // Small ones bounce as their outline touches an edge, big ones may
            // hang over it a little first.
            let hangs = !floater.is_quick && !falls;
            let edge = |extent: i64| if hangs { -extent * 2 / 5 } else { extent };
            let left = edge(floater.extent((-ONE, 0)));
            let right = width - edge(floater.extent((ONE, 0)));
            let top = edge(floater.extent((0, -ONE)));
            let bottom = height - edge(floater.extent((0, ONE)));
            let soft = ONE * 6 / 10;
            if floater.x < left && floater.speed_x < 0 || floater.x > right && floater.speed_x > 0 {
                floater.speed_x = -floater.speed_x;
                floater.hit((ONE, 0), soft);
            }
            if falls && floater.y > bottom && floater.speed_y > 0 {
                let full = ((2 * gravity * height) as u64).isqrt() as i64;
                let fall = floater.speed_y;
                floater.y = bottom;
                let mut up = fall * 8 / 10;
                // Too weak a hop: up again to some height, so they never rest.
                if up < full * 45 / 100 {
                    up = self.random.between(full * 45 / 100, full * 9 / 10);
                }
                floater.speed_y = -up;
                floater.spin += math::degrees(self.random.between(-30, 30));
                floater.hit(
                    (0, ONE),
                    ONE / 4 + ONE * 3 / 4 * fall.min(full) / full.max(1),
                );
            } else if floater.y < top && floater.speed_y < 0
                || !falls && floater.y > bottom && floater.speed_y > 0
            {
                floater.speed_y = -floater.speed_y;
                floater.hit((0, ONE), soft);
            }
            let speed = math::length(floater.speed_x, floater.speed_y);
            if speed > 0 {
                let mut target = speed;
                if !falls {
                    target += (floater.cruise - speed) * 7 * time / 10_000;
                }
                target = target.min(fastest);
                floater.speed_x = floater.speed_x * target / speed;
                floater.speed_y = floater.speed_y * target / speed;
            }
        }
        self.bumps(held);
        // Pushes by others never take a shape further out than half of it.
        for floater in &mut self.floaters {
            let out = floater.radius / 2;
            floater.x = floater.x.clamp(-out, width + out);
            floater.y = floater.y.clamp(-out, height + out);
        }
    }

    /// Elastic bumps, in which heavier shapes push lighter ones around.
    fn bumps(&mut self, held: Option<usize>) {
        for i in 0..self.floaters.len() {
            let (first, others) = self.floaters.split_at_mut(i + 1);
            let a = &mut first[i];
            for (j, b) in others.iter_mut().enumerate() {
                let j = i + 1 + j;
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let distance = math::length(dx, dy);
                // Too far for even their longest points to meet.
                if distance >= (a.radius + b.radius) * 6 / 5 || distance == 0 {
                    continue;
                }
                let n = (dx * ONE / distance, dy * ONE / distance);
                let least = a.extent(n) + b.extent((-n.0, -n.1));
                if distance >= least {
                    continue;
                }
                // What is held does not give way.
                let (weight_a, weight_b) = match held {
                    Some(h) if h == i => (1 << 30, 1),
                    Some(h) if h == j => (1, 1 << 30),
                    _ => (a.mass, b.mass),
                };
                let total = weight_a + weight_b;
                let share_a = weight_b * ONE / total;
                let share_b = ONE - share_a;
                let overlap = least - distance;
                a.x -= n.0 * (overlap * share_a / ONE) / ONE;
                a.y -= n.1 * (overlap * share_a / ONE) / ONE;
                b.x += n.0 * (overlap * share_b / ONE) / ONE;
                b.y += n.1 * (overlap * share_b / ONE) / ONE;
                // Only bounce if they move towards each other.
                let closing = ((a.speed_x - b.speed_x) * n.0 + (a.speed_y - b.speed_y) * n.1) / ONE;
                if closing <= 0 {
                    continue;
                }
                let push = closing * KEPT / 100;
                a.speed_x -= push * share_a / ONE * n.0 / ONE;
                a.speed_y -= push * share_a / ONE * n.1 / ONE;
                b.speed_x += push * share_b / ONE * n.0 / ONE;
                b.speed_y += push * share_b / ONE * n.1 / ONE;
                // A glancing hit sets them spinning: 0.16 degrees a second
                // for each pixel a second.
                let slide = ((a.speed_x - b.speed_x) * -n.1 + (a.speed_y - b.speed_y) * n.0) / ONE;
                let turn = math::degrees(slide * 16 / 100) / 256;
                a.spin += turn * share_a / ONE;
                b.spin -= turn * share_b / ONE;
                let squish = |now: i64, share: i64| now.max(0) + share / 2 + ONE / 5;
                a.hit(n, squish(a.squash, share_a));
                b.hit(n, squish(b.squash, share_b));
            }
        }
    }
}
