//! The world that Milo runs through. Everything is in pixels times 256, and up is
//! more. It moves in steps of the same length, so that it does not depend on how fast
//! the device draws.

use alloc::collections::VecDeque;

const ONE: i32 = 256;
/// How long one step is, in milliseconds.
const STEP: i32 = 4;
/// Pixels per second, at the start and at most, and how much more in each second.
const SLOWEST: i32 = 340;
const FASTEST: i32 = 820;
const FASTER: i32 = 7;
/// Pixels per second, and how much of that is lost in a second.
const JUMP: i32 = 880;
const GRAVITY: i32 = 2500;
/// The speed that is left after letting go of the key, for small jumps.
const SMALL_JUMP: i32 = 330;
/// Pressing a bit too early still counts, in milliseconds.
const EARLY: i32 = 110;

/// Where he is, and the part of him that can hit something.
pub const MILO: i32 = 110;
const FROM: i32 = MILO + 14;
const TO: i32 = MILO + 70;
const HEIGHT: i32 = 62;
/// What a bone is worth.
const BONE: u32 = 25;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Hydrant,
    Bush,
    Box,
    Boxes,
    Bone,
}

impl Kind {
    pub fn size(self) -> (i32, i32) {
        match self {
            Self::Hydrant => (34, 54),
            Self::Bush => (66, 40),
            Self::Box => (46, 44),
            Self::Boxes => (50, 86),
            Self::Bone => (38, 20),
        }
    }
}

pub struct Thing {
    pub kind: Kind,
    /// Its left side, and how high it is above the ground.
    x: i32,
    pub up: i32,
}

impl Thing {
    pub fn x(&self) -> i32 {
        self.x / ONE
    }
}

#[derive(Clone, Copy)]
pub enum Happened {
    Bone,
    /// Another hundred points.
    Hundred,
    Crash,
}

pub struct World {
    pub width: i32,
    pub things: VecDeque<Thing>,
    /// How far he has run.
    distance: i64,
    speed: i32,
    /// How high he is, and how fast he goes up.
    up: i32,
    rising: i32,
    /// The time until the next thing comes, in pixels.
    next: i32,
    /// For how long a jump is wanted that was not possible yet.
    wanted: i32,
    pub is_held: bool,
    pub bones: u32,
    /// Time that did not fill a step yet.
    left: i32,
}

/// A number from zero up to, but without, `end`.
fn random(end: i32) -> i32 {
    (uno::random_number() % end.max(1) as u64) as i32
}

impl World {
    pub fn new(width: i32) -> Self {
        Self {
            width,
            things: VecDeque::new(),
            distance: 0,
            speed: SLOWEST * ONE,
            up: 0,
            rising: 0,
            next: 260 * ONE,
            wanted: 0,
            is_held: false,
            bones: 0,
            left: 0,
        }
    }

    pub fn distance(&self) -> i64 {
        self.distance / i64::from(ONE)
    }

    pub fn score(&self) -> u32 {
        (self.distance() / 20) as u32 + self.bones * BONE
    }

    pub fn up(&self) -> i32 {
        self.up / ONE
    }

    pub fn is_rising(&self) -> bool {
        self.rising > 0
    }

    pub fn is_on_ground(&self) -> bool {
        self.up == 0 && self.rising <= 0
    }

    /// Returns whether he jumps right now, and not a bit later.
    pub fn jump(&mut self) -> bool {
        self.is_held = true;
        if self.is_on_ground() {
            self.rising = JUMP * ONE;
            return true;
        }
        self.wanted = EARLY;
        false
    }

    pub fn let_go(&mut self) {
        self.is_held = false;
        self.rising = self.rising.min(SMALL_JUMP * ONE);
    }

    pub fn drop_down(&mut self) {
        if !self.is_on_ground() {
            self.rising = self.rising.min(-JUMP * ONE);
        }
    }

    /// Lets some milliseconds pass. Returns what has happened.
    pub fn run(&mut self, milliseconds: u32) -> [Option<Happened>; 2] {
        let before = self.score() / 100;
        let mut happened = [None, None];
        self.left += milliseconds.min(200) as i32;
        while self.left >= STEP {
            self.left -= STEP;
            match self.step() {
                Some(Happened::Crash) => {
                    happened[0] = Some(Happened::Crash);
                    return happened;
                }
                Some(other) => happened[0] = Some(other),
                None => {}
            }
        }
        if self.score() / 100 > before {
            happened[1] = Some(Happened::Hundred);
        }
        happened
    }

    /// Only the way down, when the run is over.
    pub fn fall(&mut self, milliseconds: u32) {
        for _ in 0..milliseconds as i32 / STEP {
            self.go_up();
        }
    }

    fn go_up(&mut self) {
        if self.is_on_ground() {
            return;
        }
        self.up += self.rising / 1000 * STEP;
        self.rising -= GRAVITY * ONE / 1000 * STEP;
        if self.up <= 0 {
            self.up = 0;
            self.rising = 0;
        }
    }

    fn step(&mut self) -> Option<Happened> {
        self.speed = (self.speed + FASTER * ONE * STEP / 1000).min(FASTEST * ONE);
        let way = self.speed / 1000 * STEP;
        self.distance += i64::from(way);
        self.go_up();
        self.wanted = (self.wanted - STEP).max(0);
        if self.wanted > 0 && self.is_on_ground() {
            self.wanted = 0;
            self.rising = if self.is_held { JUMP } else { JUMP * 3 / 4 } * ONE;
        }
        for thing in &mut self.things {
            thing.x -= way;
        }
        while self.things.front().is_some_and(|thing| thing.x() + 100 < 0) {
            self.things.pop_front();
        }
        self.next -= way;
        if self.next <= 0 {
            self.add();
        }
        self.touch()
    }

    /// Lets something new come in at the right.
    fn add(&mut self) {
        let x = (self.width + 20) * ONE;
        let mut end = x;
        let mut add = |kind: Kind, x: i32, up: i32| {
            end = end.max(x + kind.size().0 * ONE);
            self.things.push_back(Thing { kind, x, up });
        };
        let is_late = self.speed > (SLOWEST + 100) * ONE;
        let kind = match random(if is_late { 5 } else { 3 }) {
            0 => Kind::Hydrant,
            1 => Kind::Bush,
            2 => Kind::Box,
            3 => Kind::Boxes,
            _ => Kind::Hydrant,
        };
        let is_bones = random(3) == 0;
        if is_bones {
            // Bones over nothing, in a row.
            let up = [14, 70, 110][random(3) as usize];
            for place in 0..3 {
                add(Kind::Bone, x + place * 56 * ONE, up);
            }
        } else {
            add(kind, x, 0);
            let (width, height) = kind.size();
            if is_late && kind == Kind::Hydrant && random(2) == 0 {
                add(Kind::Hydrant, x + (width + 4) * ONE, 0);
            }
            if random(3) == 0 {
                // One on the way over it, for good jumpers.
                let middle = x + (width - Kind::Bone.size().0) / 2 * ONE;
                add(Kind::Bone, middle, height + 62);
            }
        }
        // There has to be time to land and to jump again.
        let jump = self.speed / 1000 * (2 * JUMP * 1000 / GRAVITY);
        self.next = end - x + jump + jump / 4 + random(self.speed);
    }

    fn touch(&mut self) -> Option<Happened> {
        let bottom = self.up();
        // The order is from left to right, so there is no need to look at all of them.
        let near = self.things.iter().take_while(|thing| thing.x() < TO);
        for (place, thing) in near.enumerate() {
            let (width, height) = thing.kind.size();
            // Corners are round, so touching a bit is no crash. Bones are easy to get.
            let soft = if thing.kind == Kind::Bone { -10 } else { 7 };
            let is_beside = thing.x() + soft < TO && thing.x() + width - soft > FROM;
            let is_level = thing.up + soft < bottom + HEIGHT && thing.up + height - soft > bottom;
            if is_beside && is_level {
                if thing.kind != Kind::Bone {
                    return Some(Happened::Crash);
                }
                self.things.remove(place);
                self.bones += 1;
                return Some(Happened::Bone);
            }
        }
        None
    }
}
