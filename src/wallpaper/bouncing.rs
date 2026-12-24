//! The live wallpaper "Bouncing shapes": shapes drift at a pace of their own,
//! bump into each other and into the edges, squish along the bump and wobble
//! back like jelly, and pick up spin. A few small ones zip around much faster.
//!
//! The numbers are those of the home page of Pastaboard. Everything is in whole
//! numbers: places in 1/256 pixels, speeds in 1/256 pixels a second, turns in
//! 1/256 of 1/4096 of a full turn, and shares in 1/65536.

use super::shapes::{Paint, background};
use crate::spark;
use alloc::vec::Vec;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas};
use uno::outline;
use uno::shapes::{MOST_POINTS, Shape, curves};

#[path = "bouncing/hand.rs"]
mod hand;
#[path = "bouncing/math.rs"]
mod math;
#[path = "bouncing/physics.rs"]
mod physics;

pub use math::direction;
use math::{ONE, Random};

/// How the shapes move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// Drift around and bump, without up or down.
    #[default]
    Float,
    /// Fall, and hop up again from the floor.
    Bounce,
}

const BIG: usize = 8;
const QUICK: usize = 3;
const COUNT: usize = BIG + QUICK;

/// One shape.
#[derive(Clone, Copy)]
struct Floater {
    shape: Shape,
    paint: Paint,
    /// How see-through, on top of the paint.
    alpha: u32,
    /// Half of the width: the radius that it is drawn with.
    radius: i64,
    mass: i64,
    is_quick: bool,
    /// Whether it is the spark, which looks different from all others.
    is_spark: bool,
    /// The speed that it likes: bumps change it, then it eases back.
    cruise: i64,
    x: i64,
    y: i64,
    speed_x: i64,
    speed_y: i64,
    angle: i64,
    /// Turns a second, in the unit of `angle`.
    spin: i64,
    /// How squished along the last bump: -65536..=65536.
    squash: i64,
    squash_speed: i64,
    /// The direction of the last bump, with a length of 65536.
    bump: (i64, i64),
    /// Where it was drawn before and after the last step.
    before: Area,
    drawn: Area,
}

/// What the hand on the pointer does.
#[derive(Clone, Copy)]
struct Hold {
    /// The shape that is held.
    which: Option<usize>,
    /// Where the pointer was last.
    pointer: (i64, i64),
    /// From the pointer to the middle of the shape.
    offset: (i64, i64),
}

pub struct Bouncing {
    pub motion: Motion,
    screen: (i32, i32),
    /// One pixel of a phone as Pastaboard sees it, in screen pixels, x 65536.
    scale: i64,
    floaters: Vec<Floater>,
    hold: Option<Hold>,
    random: Random,
}

/// The kinds of the big and of the quick ones.
const SHAPES: [(Shape, Paint); COUNT] = [
    (Shape::Cookie(9), Paint::PrimaryContainer),
    (Shape::Flower(8), Paint::Tertiary),
    (Shape::Clover, Paint::Secondary),
    (Shape::Pentagon, Paint::Primary),
    (Shape::Cookie(12), Paint::Secondary),
    (Shape::Flower(6), Paint::Tertiary),
    (Shape::Pentagon, Paint::PrimaryContainer),
    (Shape::Cookie(7), Paint::Primary),
    (Shape::Burst(10), Paint::Tertiary),
    (Shape::Cookie(4), Paint::Primary),
    (Shape::Clover, Paint::Tertiary),
];

impl Bouncing {
    /// The same arrangement each time: spread out, and nothing overlaps.
    pub fn new(screen: (i32, i32)) -> Self {
        let screen = (screen.0.clamp(1, 16384), screen.1.clamp(1, 16384));
        let shorter = i64::from(screen.0.min(screen.1));
        // A screen 1080 high is about 870 pixels of a phone.
        let scale = shorter * ONE * 5 / (4 * 1080);
        let mut random = Random::new(7);
        let still = Floater {
            shape: Shape::Circle,
            paint: Paint::Primary,
            alpha: 256,
            radius: 0,
            mass: 1,
            is_quick: false,
            is_spark: false,
            cruise: 0,
            x: 0,
            y: 0,
            speed_x: 0,
            speed_y: 0,
            angle: 0,
            spin: 0,
            squash: 0,
            squash_speed: 0,
            bump: (ONE, 0),
            before: Area::default(),
            drawn: Area::default(),
        };
        let mut floaters = alloc::vec![still; COUNT];
        for (i, floater) in floaters.iter_mut().enumerate() {
            let (shape, paint) = SHAPES[i];
            let is_quick = i >= BIG;
            // Widths in thousandths of the shorter side, speeds in pixels of
            // the phone, turning in degrees.
            let (width, cruise, turning) = if is_quick {
                (random.between(80, 120), random.between(150, 230), 160)
            } else {
                (random.between(220, 330), random.between(28, 54), 24)
            };
            floater.shape = shape;
            floater.paint = paint;
            floater.alpha = if is_quick { 220 } else { 256 };
            floater.is_quick = is_quick;
            floater.radius = shorter * width * 256 / 2000;
            floater.cruise = cruise * scale / 256;
            floater.angle = random.between(0, 4095) * 256;
            floater.spin = math::degrees(random.between(-turning / 2, turning / 2));
        }
        let mut world = Self {
            motion: Motion::Float,
            screen,
            scale,
            floaters,
            hold: None,
            random,
        };
        world.spread();
        for i in 0..COUNT {
            let (x, y) = math::direction(world.random.between(0, 4095));
            let floater = &mut world.floaters[i];
            floater.speed_x = floater.cruise * x / ONE;
            floater.speed_y = floater.cruise * y / ONE;
            floater.mass = physics::mass(floater);
            floater.drawn = floater.area();
            floater.before = floater.drawn;
        }
        world
    }

    /// Puts each shape at the place that is furthest from those before it, and
    /// makes all of them smaller if they do not fit.
    fn spread(&mut self) {
        let (width, height) = (
            i64::from(self.screen.0) * 256,
            i64::from(self.screen.1) * 256,
        );
        for _ in 0..30 {
            let mut places = Random::new(11);
            let mut fits = true;
            for i in 0..COUNT {
                let radius = self.floaters[i].radius;
                // Big ones may hang over an edge a little.
                let margin = if i < BIG { radius / 2 } else { radius };
                let mut best = (i64::MIN, 0, 0);
                for _ in 0..200 {
                    let x = places.between(margin, (width - margin).max(margin));
                    let y = places.between(margin, (height - margin).max(margin));
                    let room = self.floaters[..i]
                        .iter()
                        .map(|other| math::length(other.x - x, other.y - y) - other.radius - radius)
                        .min()
                        .unwrap_or(0);
                    if room > best.0 {
                        best = (room, x, y);
                    }
                }
                fits &= best.0 >= 0;
                (self.floaters[i].x, self.floaters[i].y) = (best.1, best.2);
            }
            if fits {
                return;
            }
            for floater in &mut self.floaters {
                floater.radius = floater.radius * 15 / 16;
            }
        }
    }

    /// Lets the spark in at the top, once. It is as quick as the small ones.
    pub fn add_spark(&mut self) {
        if self.floaters.iter().any(|floater| floater.is_spark) {
            return;
        }
        let shorter = i64::from(self.screen.0.min(self.screen.1));
        let mut spark = self.floaters[COUNT - 1];
        spark.shape = Shape::Circle;
        spark.is_spark = true;
        spark.radius = shorter * 256 / 14;
        spark.cruise = 200 * self.scale / 256;
        (spark.x, spark.y) = (i64::from(self.screen.0) * 128, 2 * spark.radius);
        (spark.speed_x, spark.speed_y) = (spark.cruise, 2 * spark.cruise);
        spark.spin = math::degrees(180);
        spark.mass = physics::mass(&spark);
        spark.drawn = spark.area();
        spark.before = spark.drawn;
        self.floaters.push(spark);
    }

    /// Moves everything on. Longer times than 100 ms count as 100.
    pub fn step(&mut self, milliseconds: u32) {
        for floater in &mut self.floaters {
            floater.before = floater.drawn;
        }
        let mut left = i64::from(milliseconds.min(100));
        while left > 0 {
            let time = left.min(8);
            self.advance(time);
            left -= time;
        }
        for floater in &mut self.floaters {
            floater.drawn = floater.area();
        }
    }

    /// What has to be drawn again since the last step: old and new places.
    pub fn damage(&self) -> impl Iterator<Item = Area> + '_ {
        let whole = Area::new(0, 0, self.screen.0, self.screen.1);
        self.floaters
            .iter()
            .map(move |f| f.before.around(&f.drawn).overlap(&whole))
            .filter(|area| !area.is_empty())
    }

    /// Where each shape is: its middle, its radius and its speed, in pixels.
    /// For checking the movement from outside.
    #[allow(dead_code)]
    pub fn places(&self) -> impl Iterator<Item = (i32, i32, i32, i32)> + '_ {
        self.floaters.iter().map(|f| {
            let speed = math::length(f.speed_x, f.speed_y);
            let pixels = |v: i64| (v >> 8) as i32;
            (pixels(f.x), pixels(f.y), pixels(f.radius), pixels(speed))
        })
    }

    /// Draws the background and the shapes, inside of `canvas.clip`.
    pub fn draw(&self, canvas: &mut Canvas, scheme: &Scheme) {
        canvas.fill(canvas.clip.overlap(&canvas.area()), background(scheme));
        let mut points = [(0, 0); MOST_POINTS];
        for floater in &self.floaters {
            if floater.area().overlap(&canvas.clip).is_empty() {
                continue;
            }
            if floater.is_spark {
                let (x, y) = math::direction(floater.angle / 256);
                let place = |ray_x: i64, ray_y: i64| {
                    let size = floater.radius / 4;
                    let turned = (
                        (ray_x * x - ray_y * y) / ONE * size / spark::REACH,
                        (ray_x * y + ray_y * x) / ONE * size / spark::REACH,
                    );
                    floater.place(turned)
                };
                outline::fill(canvas, spark::steps(place), spark::COLOR, 256);
                continue;
            }
            let count = floater.outline(&mut points);
            let (color, alpha) = floater.paint.color(scheme);
            let alpha = alpha * floater.alpha / 256;
            outline::fill(canvas, curves(&points[..count]), color, alpha);
        }
    }
}

impl Floater {
    /// How much it is flatter along the bump and wider across it.
    fn stretch(&self) -> (i64, i64) {
        // A full squash changes it by a fifth.
        let change = self.squash / 5;
        (ONE - change, ONE + change)
    }

    /// The points of the outline on the screen, in 1/64 pixels.
    fn outline(&self, points: &mut [(i32, i32); MOST_POINTS]) -> usize {
        let turn = (self.angle / 256) as i32;
        let count = self.shape.points((self.radius / 4) as i32, turn, points);
        for point in &mut points[..count] {
            *point = self.place((point.0.into(), point.1.into()));
        }
        count
    }

    /// Where a point of the outline is on the screen, once it is squished.
    fn place(&self, (x, y): (i64, i64)) -> (i32, i32) {
        let (along, across) = self.stretch();
        let (bump_x, bump_y) = self.bump;
        let part = |a: i64, b: i64| (along - across) * (a * b / ONE) / ONE;
        let (xx, xy, yy) = (
            across + part(bump_x, bump_x),
            part(bump_x, bump_y),
            across + part(bump_y, bump_y),
        );
        (
            (self.x / 4 + (x * xx + y * xy) / ONE) as i32,
            (self.y / 4 + (x * xy + y * yy) / ONE) as i32,
        )
    }

    /// All pixels that it can touch.
    fn area(&self) -> Area {
        let (along, across) = self.stretch();
        let reach = self.radius * along.max(across) / ONE + 2 * 256;
        let (left, top) = ((self.x - reach) >> 8, (self.y - reach) >> 8);
        let size = ((2 * reach) >> 8) + 2;
        Area::new(left as i32, top as i32, size as i32, size as i32)
    }
}
