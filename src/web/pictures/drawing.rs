//! Draws SVG: shapes with colors, which can have any size.

use super::path::{Numbers, Path, Point, Ring};
use super::{Picture, SOLID};
use crate::css::cascade::{Cascade, Origin, Scopes, Source, Styles};
use crate::css::color::Color;
use crate::css::math::{cosine, round, sine};
use crate::css::media::Window;
use crate::css::select::States;
use crate::css::sheet::Sheet;
use crate::css::style::{Display, TextStyle};
use crate::pages::parse;
use crate::pages::tree::{Element, Id, Tree, atom};
use alloc::sync::Arc;
use alloc::vec::Vec;
use uno::drawing::Canvas;
use uno::outline::{self, Step};

/// Moves and turns points: x' = a x + c y + e, and y' = b x + d y + f.
#[derive(Clone, Copy)]
struct Change([f32; 6]);

const SAME: Change = Change([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

impl Change {
    fn at(self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// First the other one, then this one.
    fn after(self, other: Self) -> Self {
        let [a, b, c, d, ..] = self.0;
        let [oa, ob, oc, od, oe, of] = other.0;
        let (e, f) = self.at((oe, of));
        Self([
            a * oa + c * ob,
            b * oa + d * ob,
            a * oc + c * od,
            b * oc + d * od,
            e,
            f,
        ])
    }

    /// Puts a part of the plane into the middle of an area, as large as possible.
    fn fit(corner: Point, view: Point, area: Point) -> Self {
        let scale = (area.0 / view.0).min(area.1 / view.1);
        let x = (area.0 - view.0 * scale) / 2.0 - corner.0 * scale;
        let y = (area.1 - view.1 * scale) / 2.0 - corner.1 * scale;
        Self([scale, 0.0, 0.0, scale, x, y])
    }

    /// How much larger things get, more or less.
    fn factor(self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        crate::css::math::root((a * d - b * c).abs())
    }

    fn read(text: &str) -> Self {
        let mut result = SAME;
        for part in text.split(')') {
            let Some((name, values)) = part.split_once('(') else {
                continue;
            };
            let values: Vec<f32> = Numbers(values).collect();
            let get = |place: usize| values.get(place).copied();
            let first = get(0).unwrap_or(0.0);
            let name = name.trim_matches(|c: char| c.is_ascii_whitespace() || c == ',');
            let one = match name {
                "matrix" => match values[..] {
                    [a, b, c, d, e, f] => Self([a, b, c, d, e, f]),
                    _ => SAME,
                },
                "translate" => Self([1.0, 0.0, 0.0, 1.0, first, get(1).unwrap_or(0.0)]),
                "scale" => Self([first, 0.0, 0.0, get(1).unwrap_or(first), 0.0, 0.0]),
                "rotate" => Self::turn(first, (get(1).unwrap_or(0.0), get(2).unwrap_or(0.0))),
                _ => SAME,
            };
            result = result.after(one);
        }
        result
    }

    /// Turns everything around a point.
    fn turn(degrees: f32, (x, y): Point) -> Self {
        let (cos, sin) = (cosine(degrees), sine(degrees));
        let turn = Self([cos, sin, -sin, cos, 0.0, 0.0]);
        let to = Self([1.0, 0.0, 0.0, 1.0, x, y]);
        let back = Self([1.0, 0.0, 0.0, 1.0, -x, -y]);
        to.after(turn).after(back)
    }
}

struct Shape {
    rings: Vec<Ring>,
    color: Color,
    /// How wide the pen is, if this is only a line.
    pen: Option<f32>,
    /// Is the inside of two rings a hole?
    has_holes: bool,
}

/// All shapes, and the part of the plane that gets shown.
pub struct Drawing {
    shapes: Vec<Shape>,
    corner: Point,
    view: Point,
    size: (i32, i32),
}

const DEEPEST: usize = 30;
const MOST_SHAPES: usize = 5000;

impl Drawing {
    /// Reads a file.
    pub fn read(text: &str) -> Option<Self> {
        let tree = parse::read(text).tree;
        let root = tree.find("svg")?;
        let sheets = tree.inside(crate::pages::tree::TOP);
        let sheets = sheets.filter(|&id| tree.is(id, "style")).map(|id| {
            let text = tree.raw_text(id);
            Source {
                sheet: Arc::new(Sheet::read(&text, None)),
                origin: Origin::Page,
                layer: None,
            }
        });
        let window = Window {
            width: 1000,
            height: 1000,
            is_dark: false,
        };
        let rules = Scopes::new(&sheets.collect::<Vec<_>>(), core::iter::empty(), &window);
        let states = States::default();
        let styles = Cascade::new(&tree, &rules, &states, window).run();
        Self::new(&tree, root, &styles)
    }

    /// Takes a drawing out of a page.
    pub fn new(tree: &Tree, root: Id, styles: &Styles) -> Option<Self> {
        let element = tree.element(root)?;
        let number = |name: &str| {
            let value = element.get(name)?;
            Numbers(value).next().filter(|_| !value.contains('%'))
        };
        let (width, height) = (number("width"), number("height"));
        let plain = (width.unwrap_or(300.0), height.unwrap_or(150.0));
        let (corner, view) = view_of(element).unwrap_or(((0.0, 0.0), plain));
        let size = match (width, height) {
            (Some(width), Some(height)) => (width, height),
            (Some(width), None) => (width, width * view.1 / view.0),
            (None, Some(height)) => (height * view.0 / view.1, height),
            _ => view,
        };
        let mut reader = Reader {
            tree,
            styles,
            shapes: Vec::new(),
        };
        reader.group(root, SAME, 1.0, None, 0);
        Some(Self {
            shapes: reader.shapes,
            corner,
            view,
            size: (round(size.0).max(1), round(size.1).max(1)),
        })
    }

    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// Draws everything into a picture of this size, in the middle of it.
    pub fn draw(&self, width: i32, height: i32, turn: f32) -> Option<Picture> {
        let mut result = Picture::empty(width, height)?;
        let change = Change::fit(self.corner, self.view, (width as f32, height as f32));
        let middle = (width as f32 / 2.0, height as f32 / 2.0);
        let change = Change::turn(turn, middle).after(change);
        let mut cover = crate::picture::filled(0u32, result.pixels.len()).ok()?;
        for shape in &self.shapes {
            cover.fill(0);
            let steps = shape.steps(change);
            let mut canvas = Canvas::new(&mut cover, width as u32, height as u32);
            let steps = steps.iter().copied();
            if shape.has_holes {
                outline::fill_with_holes(&mut canvas, steps, 0xFF, 256);
            } else {
                outline::fill(&mut canvas, steps, 0xFF, 256);
            }
            for (pixel, cover) in result.pixels.iter_mut().zip(&cover) {
                let share = (cover & 0xFF) * (shape.color.0 >> 24) / 255;
                if share > 0 {
                    *pixel = over(*pixel, shape.color.0, share);
                }
            }
        }
        Some(result)
    }
}

/// Puts a color on a pixel that may be see-through itself.
fn over(below: u32, color: u32, share: u32) -> u32 {
    if share == 255 {
        return color | SOLID;
    }
    let old = (below >> 24) * (255 - share) / 255;
    let alpha = share + old;
    let part = |shift: u32| {
        let (one, two) = (below >> shift & 0xFF, color >> shift & 0xFF);
        ((one * old + two * share) / alpha) << shift
    };
    alpha << 24 | part(16) | part(8) | part(0)
}

fn units((x, y): Point) -> (i32, i32) {
    let unit = |value: f32| round(value.clamp(-20_000.0, 20_000.0) * 64.0);
    (unit(x), unit(y))
}

/// Adds a ring that always goes the same way around, so that they add up.
fn push_ring(steps: &mut Vec<Step>, points: &[Point]) {
    let next = points.iter().cycle().skip(1);
    let around: f32 = points
        .iter()
        .zip(next)
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    let mut add = |place: usize, point: Point| {
        let (x, y) = units(point);
        steps.push(if place == 0 {
            Step::Move(x, y)
        } else {
            Step::Line(x, y)
        });
    };
    if around < 0.0 {
        let points = points.iter().rev().enumerate();
        points.for_each(|(place, &point)| add(place, point));
    } else {
        let points = points.iter().enumerate();
        points.for_each(|(place, &point)| add(place, point));
    }
}

impl Shape {
    fn steps(&self, change: Change) -> Vec<Step> {
        let mut steps = Vec::new();
        let Some(pen) = self.pen else {
            for (ring, _) in &self.rings {
                for (place, &point) in ring.iter().enumerate() {
                    let (x, y) = units(change.at(point));
                    steps.push(if place == 0 {
                        Step::Move(x, y)
                    } else {
                        Step::Line(x, y)
                    });
                }
            }
            return steps;
        };
        let half = (pen * change.factor() / 2.0).max(0.35);
        for (ring, is_closed) in &self.rings {
            let mut points: Vec<Point> = ring.iter().map(|&point| change.at(point)).collect();
            if *is_closed {
                points.push(points[0]);
            }
            let last = points.len() - 1;
            for (place, pair) in points.windows(2).enumerate() {
                let (one, two) = (pair[0], pair[1]);
                let (x, y) = (two.0 - one.0, two.1 - one.1);
                let length = crate::css::math::root(x * x + y * y);
                if length < 0.001 {
                    continue;
                }
                let (x, y) = (x / length * half, y / length * half);
                push_ring(
                    &mut steps,
                    &[
                        (one.0 - y, one.1 + x),
                        (two.0 - y, two.1 + x),
                        (two.0 + y, two.1 - x),
                        (one.0 + y, one.1 - x),
                    ],
                );
                // Something round in every bend.
                if half > 0.6 && (place + 1 < last || *is_closed) {
                    let around = (0..12).map(|step| {
                        let angle = step as f32 * 30.0;
                        (two.0 + half * cosine(angle), two.1 + half * sine(angle))
                    });
                    push_ring(&mut steps, &around.collect::<Vec<_>>());
                }
            }
        }
        steps
    }
}

struct Reader<'a> {
    tree: &'a Tree,
    styles: &'a Styles,
    shapes: Vec<Shape>,
}

impl Reader<'_> {
    /// `outer` is the look of what uses a part from somewhere else.
    fn group(
        &mut self,
        id: Id,
        change: Change,
        opacity: f32,
        outer: Option<&TextStyle>,
        depth: usize,
    ) {
        if depth > DEEPEST {
            return;
        }
        for child in self.tree.children(id) {
            self.node(child, change, opacity, outer, depth);
        }
    }

    fn node(
        &mut self,
        id: Id,
        change: Change,
        opacity: f32,
        outer: Option<&TextStyle>,
        depth: usize,
    ) {
        let Some(element) = self.tree.element(id) else {
            return;
        };
        let Some(style) = self.styles.get(id) else {
            return;
        };
        if style.display == Display::None || self.shapes.len() >= MOST_SHAPES {
            return;
        }
        let change = match element.get("transform") {
            Some(text) => change.after(Change::read(text)),
            None => change,
        };
        let opacity = opacity * style.opacity;
        let number = |name: &str| element.get(name).and_then(|text| Numbers(text).next());
        let or_zero = |name: &str| number(name).unwrap_or(0.0);
        if element.is("g") || element.is("a") || element.is("switch") {
            let outer = outer.filter(|_| !element.has("fill"));
            self.group(id, change, opacity, outer, depth + 1);
            return;
        }
        if element.is("svg") {
            let place = Change([1.0, 0.0, 0.0, 1.0, or_zero("x"), or_zero("y")]);
            let own = (number("width"), number("height"));
            let change = change.after(place).after(inner(element, own));
            self.group(id, change, opacity, outer, depth + 1);
            return;
        }
        if element.is("use") {
            let link = element.get("href").or_else(|| element.get("xlink:href"));
            let name = link.and_then(|link| link.strip_prefix('#')).map(atom);
            let mut nodes = self.tree.inside(crate::pages::tree::TOP);
            let found = nodes.find(|&node| {
                let element = self.tree.element(node);
                element.is_some_and(|element| Some(element.id) == name && element.id != 0)
            });
            let Some(found) = found else { return };
            let (x, y) = (or_zero("x"), or_zero("y"));
            let change = change.after(Change([1.0, 0.0, 0.0, 1.0, x, y]));
            let text = &style.text;
            if self.tree.is(found, "symbol") || self.tree.is(found, "svg") {
                let own = self.tree.element(found);
                let size = |name: &str| number(name).or_else(|| Numbers(own?.get(name)?).next());
                let size = (size("width"), size("height"));
                let change = own.map_or(change, |own| change.after(inner(own, size)));
                self.group(found, change, opacity, Some(text), depth + 1);
            } else if depth < DEEPEST {
                self.node(found, change, opacity, Some(text), depth + 1);
            }
            return;
        }
        let mut path = Path::default();
        if element.is("path") {
            path.read(element.get("d").unwrap_or(""));
        } else if element.is("rect") {
            let (rx, ry) = (number("rx"), number("ry"));
            path.area(
                (or_zero("x"), or_zero("y")),
                (or_zero("width"), or_zero("height")),
                (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0)),
            );
        } else if element.is("circle") {
            let radius = or_zero("r");
            path.ellipse((or_zero("cx"), or_zero("cy")), (radius, radius));
        } else if element.is("ellipse") {
            path.ellipse(
                (or_zero("cx"), or_zero("cy")),
                (or_zero("rx"), or_zero("ry")),
            );
        } else if element.is("line") {
            path.start((or_zero("x1"), or_zero("y1")));
            path.line((or_zero("x2"), or_zero("y2")));
        } else if element.is("polygon") || element.is("polyline") {
            let points = element.get("points").unwrap_or("");
            path.points(points, element.is("polygon"));
        } else {
            return;
        }
        if !style.text.is_visible {
            return;
        }
        let mut rings = path.rings;
        for (ring, _) in &mut rings {
            ring.iter_mut().for_each(|point| *point = change.at(*point));
        }
        let own = self.look(id, element, &style.text, outer);
        // One around several shapes can say it for all of them.
        let mut around = self.tree.around(id);
        let rule = around.find_map(|id| self.tree.element(id)?.get("fill-rule"));
        let has_holes = rule == Some("evenodd");
        let share = |name: &str| opacity * number(name).unwrap_or(1.0);
        if let Some(color) = own.0 {
            self.shapes.push(Shape {
                rings: rings.clone(),
                color: faded(color, share("fill-opacity")),
                pen: None,
                has_holes,
            });
        }
        if let Some(color) = own.1 {
            self.shapes.push(Shape {
                rings,
                color: faded(color, share("stroke-opacity")),
                pen: Some(style.text.stroke_width * change.factor()),
                has_holes: false,
            });
        }
    }

    /// The colors to fill a shape with and to draw its line.
    fn look(
        &self,
        id: Id,
        element: &Element,
        own: &TextStyle,
        outer: Option<&TextStyle>,
    ) -> (Option<Color>, Option<Color>) {
        let text = outer.unwrap_or(own);
        let color = text.color;
        let gradient = |name: &str| {
            let mut around = self.tree.around(id);
            let value = around.find_map(|id| self.tree.element(id)?.get(name))?;
            let name = value
                .strip_prefix("url(")?
                .trim_start_matches(['"', '\'', '#']);
            let end = name.find(['"', '\'', ')'])?;
            self.first_color(atom(&name[..end]), 0)
        };
        let fill = if element.has("fill") { own } else { text };
        let stroke = if element.has("stroke") { own } else { text };
        (
            fill.fill
                .map(|paint| paint.color(color))
                .or_else(|| gradient("fill")),
            stroke
                .stroke
                .map(|paint| paint.color(color))
                .or_else(|| gradient("stroke")),
        )
    }

    /// One color that stands for a gradient.
    fn first_color(&self, name: u64, depth: usize) -> Option<Color> {
        let mut nodes = self.tree.inside(crate::pages::tree::TOP);
        let found = nodes.find(|&node| self.tree.element(node).is_some_and(|e| e.id == name))?;
        let stops = self
            .tree
            .inside(found)
            .filter(|&id| self.tree.is(id, "stop"));
        let stops: Vec<Id> = stops.collect();
        let Some(&middle) = stops.get(stops.len() / 2) else {
            let link = self.tree.element(found)?;
            let link = link.get("href").or_else(|| link.get("xlink:href"))?;
            let other = atom(link.strip_prefix('#')?);
            return (depth < 4).then(|| self.first_color(other, depth + 1))?;
        };
        let element = self.tree.element(middle)?;
        let text = element.get("stop-color").or_else(|| {
            let (_, rest) = element.get("style")?.split_once("stop-color:")?;
            Some(rest.split(';').next().unwrap_or(rest))
        });
        let tokens = crate::css::token::tokens(text.unwrap_or("black"));
        match crate::css::color::read(tokens.first()?, false)? {
            crate::css::color::Paint::Color(color) => Some(color),
            crate::css::color::Paint::Text => Some(crate::css::color::BLACK),
        }
    }
}

/// The part of its own plane that a drawing shows: a corner and a size.
fn view_of(element: &Element) -> Option<(Point, Point)> {
    let view = element.get("viewbox").or_else(|| element.get("viewBox"))?;
    let view: Vec<f32> = Numbers(view).collect();
    match view[..] {
        [x, y, w, h] if w > 0.0 && h > 0.0 => Some(((x, y), (w, h))),
        _ => None,
    }
}

/// How a drawing inside of another one gets to its size there.
fn inner(element: &Element, size: (Option<f32>, Option<f32>)) -> Change {
    match (view_of(element), size) {
        (Some((corner, view)), (Some(width), Some(height))) => {
            Change::fit(corner, view, (width, height))
        }
        _ => SAME,
    }
}

fn faded(color: Color, share: f32) -> Color {
    let alpha = round((color.0 >> 24) as f32 * share.clamp(0.0, 1.0)) as u32;
    Color(color.plain() | alpha << 24)
}
