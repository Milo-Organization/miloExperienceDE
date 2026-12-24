//! How the world looks. All colors come from the desktop.

use super::milo::Pose;
use super::world::{Kind, MILO};
use super::{Game, State};
use alloc::format;
use alloc::string::String;
use uno::color::Scheme;
use uno::drawing::{Area, Canvas, mix};
use uno::shapes::Shape;
use uno::text::{self, Style};
use uno::widgets::Ui;

impl Game {
    pub fn draw_all(&self, canvas: &mut Canvas, ui: &Ui) {
        let scheme = &ui.scheme;
        let area = canvas.area();
        let ground = Self::ground(area);
        let way = self.world.distance();
        draw_sky(canvas, scheme, area, ground, way);
        draw_ground(canvas, scheme, area, ground, way);
        for thing in &self.world.things {
            let (width, height) = thing.kind.size();
            let y = ground - thing.up - height;
            // Bones float up and down a bit.
            let place = Area::new(thing.x(), y, width, height);
            draw_thing(canvas, scheme, thing.kind, place);
        }
        let pose = match self.state {
            State::Ready => Pose::Stands,
            _ if self.world.is_on_ground() => match self.state {
                State::Over(_) => Pose::Stands,
                _ => Pose::Runs,
            },
            _ if self.world.is_rising() => Pose::Rises,
            _ => Pose::Falls,
        };
        let up = self.world.up();
        // His shadow gets smaller when he is up.
        let shadow = (74 - up / 4).max(20);
        let place = Area::new(MILO + 40 - shadow / 2, ground + 3, shadow, 8);
        canvas.round(place, 4, 0, 50);
        self.milo.draw(canvas, (MILO, ground + 6 - up), way, pose);
        self.draw_score(canvas, scheme, area);
        self.draw_words(canvas, scheme, area, ground);
    }

    fn draw_score(&self, canvas: &mut Canvas, scheme: &Scheme, area: Area) {
        let score = format!("{:05}", self.world.score());
        let style = Style::TITLE_LARGE;
        let x = area.width - 20 - text::width(style, &score);
        canvas.write(x, 12, style, &score, scheme.on_surface);
        if self.best > 0 {
            let best = format!("Best {}", self.best);
            let x = area.width - 20 - text::width(Style::LABEL, &best);
            canvas.write(x, 48, Style::LABEL, &best, scheme.on_surface_quiet);
        }
        draw_bone(canvas, Area::new(20, 20, 34, 18), scheme.primary);
        let bones = format!("{}", self.world.bones);
        canvas.write(62, 17, Style::TITLE, &bones, scheme.on_surface);
    }

    fn draw_words(&self, canvas: &mut Canvas, scheme: &Scheme, area: Area, ground: i32) {
        let (title, words): (&str, String) = match self.state {
            State::Ready => (
                "Milo Run",
                "Space or a click makes him jump. Holding it jumps higher.".into(),
            ),
            State::Paused => ("Paused", "Jump to go on".into()),
            State::Over(_) if self.is_record => (
                "New record!",
                format!("{} points. Jump to run again.", self.world.score()),
            ),
            State::Over(_) => (
                "Oh no, poor Milo",
                format!("{} points. Jump to run again.", self.world.score()),
            ),
            State::Running => return,
        };
        let width = text::width(Style::TITLE_LARGE, title).max(text::width(Style::BODY, &words));
        let height = 88;
        let place = Area::new(
            (area.width - width - 64) / 2,
            ((ground - 90 - height) / 2).max(60),
            width + 64,
            height,
        );
        canvas.shadow(place, 28, 24, 6, 0, 60);
        canvas.round(place, 28, scheme.container_high, 256);
        let above = Area::new(place.x, place.y + 12, place.width, 36);
        canvas.write_in(above, Style::TITLE_LARGE, title, scheme.primary);
        let below = Area::new(place.x, place.y + 50, place.width, 22);
        canvas.write_in(below, Style::BODY, &words, scheme.on_surface_quiet);
    }
}

fn draw_sky(canvas: &mut Canvas, scheme: &Scheme, area: Area, ground: i32, way: i64) {
    let sky = Area::new(0, 0, area.width, ground);
    canvas.fade(sky, scheme.primary_container, scheme.surface);
    // The sun turns slowly.
    let sun = (area.width * 3 / 4, ground * 2 / 5);
    let light = mix(scheme.primary_container, scheme.tertiary, 120);
    canvas.shape(sun, 58, Shape::Cookie(12), (way / 12) as i32, light, 256);
    // Things that are further away move less.
    let cloud = mix(scheme.primary_container, scheme.surface, 170);
    for (x, _) in repeated(way / 14, 420, area.width, 200) {
        for (left, up, radius) in [(0, 0, 20), (28, 12, 27), (62, 2, 22)] {
            canvas.circle(x + left, ground / 4 + 8 - up, radius, cloud, 256);
        }
        canvas.round(Area::new(x - 20, ground / 4 + 4, 104, 26), 13, cloud, 256);
    }
    let clip = canvas.clip;
    canvas.clip = clip.overlap(&sky);
    for (slower, every, radius, strength) in [(7, 380, 260, 60), (3, 270, 170, 105)] {
        let color = mix(scheme.surface, scheme.primary, strength);
        for (x, index) in repeated(way / slower, every, area.width, radius * 2) {
            // Not all of them are as high.
            let down = [0, 34, 14][(index % 3) as usize];
            let middle = ground + radius * 2 / 3 + down;
            canvas.circle(x + radius, middle, radius, color, 256);
        }
    }
    canvas.clip = clip;
}

/// Where things are that come again and again, and their numbers.
fn repeated(way: i64, every: i64, width: i32, size: i32) -> impl Iterator<Item = (i32, i64)> {
    let first = (way - i64::from(size)).div_euclid(every);
    let last = (way + i64::from(width)).div_euclid(every);
    (first..=last).map(move |index| ((index * every - way) as i32, index.rem_euclid(1 << 20)))
}

fn draw_ground(canvas: &mut Canvas, scheme: &Scheme, area: Area, ground: i32, way: i64) {
    let below = Area::new(0, ground, area.width, area.height - ground);
    let color = mix(scheme.surface, scheme.primary, 150);
    canvas.fill(below, color);
    canvas.fill(Area::new(0, ground, area.width, 4), scheme.primary);
    let dark = mix(color, scheme.surface, 70);
    for (x, index) in repeated(way, 130, area.width, 60) {
        let y = ground + 16 + (index * 37 % 5) as i32 * (area.height - ground - 30).max(5) / 5;
        let width = 18 + (index * 13 % 4) as i32 * 9;
        canvas.round(Area::new(x, y, width, 5), 2, dark, 256);
    }
}

fn draw_thing(canvas: &mut Canvas, scheme: &Scheme, kind: Kind, area: Area) {
    let Area {
        x,
        y,
        width,
        height,
    } = area;
    match kind {
        Kind::Bone => draw_bone(canvas, area, scheme.tertiary),
        Kind::Hydrant => {
            let red = scheme.error;
            let dark = mix(red, 0, 70);
            canvas.round(Area::new(x + 2, y + 24, width - 4, 14), 5, dark, 256);
            canvas.round(Area::new(x + 6, y + 8, width - 12, height - 8), 4, red, 256);
            canvas.round(Area::new(x + 6, y, width - 12, 18), 11, red, 256);
            canvas.round(Area::new(x + 3, y + 14, width - 6, 6), 3, dark, 256);
            canvas.round(Area::new(x, y + height - 8, width, 8), 3, dark, 256);
            canvas.circle(x + width / 2, y + 31, 6, mix(red, 0x00FF_FFFF, 120), 256);
        }
        Kind::Bush => {
            // Leaves are green in any colors, but fit to them a bit.
            let green = mix(0x0043_A047, scheme.primary, 50);
            let dark = mix(green, 0, 60);
            for (at, up, radius, color) in [
                (15, 14, 15, dark),
                (51, 15, 15, dark),
                (33, 22, 18, green),
                (20, 11, 11, green),
                (47, 11, 11, green),
            ] {
                canvas.circle(x + at, y + height - up, radius, color, 256);
            }
            for (at, up) in [(26, 28), (42, 20), (18, 12), (52, 14)] {
                canvas.circle(x + at, y + height - up, 2, scheme.tertiary_container, 256);
            }
        }
        Kind::Box => draw_box(canvas, area),
        Kind::Boxes => {
            draw_box(canvas, Area::new(x, y + 44, width, height - 44));
            draw_box(canvas, Area::new(x + 5, y, width - 10, 43));
        }
    }
}

fn draw_box(canvas: &mut Canvas, area: Area) {
    const WOOD: u32 = 0x00C8_965A;
    let dark = mix(WOOD, 0, 80);
    canvas.round(area, 5, dark, 256);
    canvas.round(area.inside(3), 3, WOOD, 256);
    for part in 1..3 {
        let y = area.y + area.height * part / 3;
        canvas.fill(Area::new(area.x + 3, y - 1, area.width - 6, 2), dark);
    }
    // A paw print, so everyone knows who it is for.
    let icon = uno::icons::Icon::PAW;
    canvas.icon(area, 20, icon, mix(WOOD, 0, 120));
}

fn draw_bone(canvas: &mut Canvas, area: Area, color: u32) {
    let radius = area.height * 3 / 10;
    let middle = area.y + area.height / 2;
    for x in [area.x + radius, area.right() - radius - 1] {
        canvas.circle(x, middle - radius + 1, radius, color, 256);
        canvas.circle(x, middle + radius - 1, radius, color, 256);
    }
    let bar = Area::new(
        area.x + radius,
        middle - radius * 3 / 4,
        area.width - 2 * radius,
        radius * 3 / 2,
    );
    canvas.fill(bar, color);
}
