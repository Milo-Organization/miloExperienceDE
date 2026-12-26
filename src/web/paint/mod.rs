//! Turns a page where everything has its place into a list of things to draw, in the
//! order in which they cover each other.

mod back;
mod border;
mod gradient;
pub mod marks;
pub mod surface;
mod text;

use crate::css::math::round;
use crate::css::style::{Display, Position, Side, Style};
use crate::flow::boxes::{Block, BoxId, Bullet, Kind, TextItem, Thing};
use crate::flow::{Fragment, Page, What};
use crate::pages::tree::{Id, Tree};
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use uno::drawing::{Area, Corners};

/// What sticks out of this does not get drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clip {
    pub area: Area,
    pub corners: Corners,
}

pub enum Shape {
    /// What is behind something: a border, colors, pictures and shadows. Says how
    /// wide the border is, and whether the start and the end are here.
    Box([i32; 4], (bool, bool)),
    Text {
        item: Rc<TextItem>,
        range: Range<usize>,
        is_right_to_left: bool,
        has_dots: bool,
    },
    Bullet(Bullet),
    Picture(Arc<str>),
    Field(Id),
    Drawing(Id),
    /// The controls of something that plays.
    Sound(Id),
    Film(Id),
}

/// What something does when the page moves.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hold {
    /// It moves with everything else.
    None,
    /// It stays where it is in the window.
    Window,
    /// It moves until it is this far from the top of the window, and stays there
    /// until the box around it ends. `own` and `last` are on the page.
    Top { edge: i32, own: i32, last: i32 },
}

impl Hold {
    /// How much further down something is on the page than without this.
    pub fn shift(self, scroll: i32) -> i32 {
        match self {
            Self::None => 0,
            Self::Window => scroll,
            Self::Top { edge, own, last } => (scroll + edge - own).clamp(0, (last - own).max(0)),
        }
    }
}

pub struct Item {
    pub area: Area,
    pub clip: Option<Clip>,
    /// From nothing to 256.
    pub alpha: u32,
    pub hold: Hold,
    /// Which element this is, for clicks.
    pub node: Option<Id>,
    pub style: Arc<Style>,
    pub shape: Shape,
}

/// Everything on a page. Later things cover the ones before.
#[derive(Default)]
pub struct List {
    pub items: Vec<Item>,
    /// Where every element is, also if it draws nothing.
    pub areas: BTreeMap<Id, (Area, Hold)>,
    /// The one whose background fills the window.
    pub page: Option<Arc<Style>>,
    pub width: i32,
    pub height: i32,
}

/// What comes first in a group of things that cover each other: the number that the
/// page gives, then floating things after others, then the order on the page.
type Rank = (i32, u8, usize);

enum Entry {
    Item(Item),
    Group(usize),
}

#[derive(Default)]
struct Group {
    parts: Vec<(Rank, Vec<Entry>)>,
}

/// Where new things go: into which group, and there into which parts.
#[derive(Clone, Copy)]
struct Target {
    group: usize,
    flow: usize,
    floats: usize,
}

/// What everything in a box takes over from it.
#[derive(Clone, Copy)]
struct Around {
    clip: Option<Clip>,
    alpha: f32,
    hold: Hold,
    is_member: bool,
    /// Where the inside of the box ends.
    bottom: i32,
}

struct Lister<'a> {
    boxes: &'a [Block],
    tree: &'a Tree,
    groups: Vec<Group>,
    count: usize,
    page: Option<BoxId>,
    areas: BTreeMap<Id, (Area, Hold)>,
}

const DEEPEST: usize = 300;

pub fn list(page: &Page, boxes: &[Block], tree: &Tree) -> List {
    let mut lister = Lister {
        boxes,
        tree,
        groups: Vec::from([Group::default()]),
        count: 0,
        page: None,
        areas: BTreeMap::new(),
    };
    lister.page = lister.find_page(page.root.of);
    let around = Around {
        clip: None,
        alpha: 1.0,
        hold: Hold::None,
        is_member: false,
        bottom: page.height,
    };
    let target = Target {
        group: 0,
        flow: lister.part(0, (0, 0, 0)),
        floats: lister.part(0, (0, 1, 0)),
    };
    lister.add(&page.root, (0, 0), around, target, 0);
    let fixed = Around {
        hold: Hold::Window,
        ..around
    };
    for piece in &page.fixed {
        if let What::Box(fragment) = &piece.what {
            lister.add(fragment, (piece.x, piece.y), fixed, target, 0);
        }
    }
    let mut items = Vec::new();
    lister.empty(0, &mut items);
    List {
        items,
        areas: lister.areas,
        page: lister.page.map(|page| boxes[page].style.clone()),
        width: page.width,
        height: page.height,
    }
}

fn has_back(style: &Style) -> bool {
    !style.back_color.color(style.text.color).is_nothing() || !style.backs.is_empty()
}

/// The corners in pixels.
pub fn corners(style: &Style, area: Area) -> Corners {
    let room = area.width.min(area.height);
    let [top_left, top_right, bottom_right, bottom_left] =
        [0, 1, 2, 3].map(|corner| style.radius[corner].or_zero(room).max(0));
    Corners {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    }
}

impl Lister<'_> {
    /// The background of "body" is the one of the page, unless "html" has its own.
    fn find_page(&self, root: BoxId) -> Option<BoxId> {
        if has_back(&self.boxes[root].style) {
            return Some(root);
        }
        let body = self.boxes.iter().position(|block| {
            let is_body = |id| self.tree.is(id, "body");
            block.node.is_some_and(is_body) && has_back(&block.style)
        });
        Some(body.unwrap_or(root))
    }

    fn part(&mut self, group: usize, rank: Rank) -> usize {
        let parts = &mut self.groups[group].parts;
        parts.push((rank, Vec::new()));
        parts.len() - 1
    }

    fn push(&mut self, target: (usize, usize), item: Item) {
        self.groups[target.0].parts[target.1]
            .1
            .push(Entry::Item(item));
    }

    fn add(
        &mut self,
        fragment: &Fragment,
        (x, y): (i32, i32),
        around: Around,
        target: Target,
        depth: usize,
    ) {
        let block = &self.boxes[fragment.of];
        let style = &block.style;
        if style.is_gone || depth > DEEPEST {
            return;
        }
        let mut area = Area::new(x, y, fragment.width, fragment.height);
        // What is inside another box keeps its size, so this is only for bars and lines.
        if style.scale != (1.0, 1.0) && fragment.pieces.is_empty() {
            area = scaled(style, area);
        }
        let is_placed = style.position != Position::Static;
        let z = style.z.filter(|_| is_placed || around.is_member);
        let is_alone = z.is_some()
            || style.opacity < 1.0
            || style.is_moved()
            || matches!(style.position, Position::Fixed | Position::Sticky);
        let mut target = target;
        // Where the box itself goes, which is behind everything in it.
        let mut behind = (target.group, target.flow);
        self.count += 1;
        if is_alone {
            let rank = (z.unwrap_or(0), 2, self.count);
            let part = self.part(target.group, rank);
            let group = self.groups.len();
            self.groups.push(Group::default());
            self.groups[target.group].parts[part]
                .1
                .push(Entry::Group(group));
            behind = (group, self.part(group, (i32::MIN, 0, 0)));
            target = Target {
                group,
                flow: self.part(group, (0, 0, 0)),
                floats: self.part(group, (0, 1, 0)),
            };
        } else if is_placed {
            target.flow = self.part(target.group, (0, 2, self.count));
            self.count += 1;
            target.floats = self.part(target.group, (0, 2, self.count));
            behind.1 = target.flow;
        } else if style.float != Side::None {
            target.flow = target.floats;
            behind.1 = target.floats;
        }
        let mut around = around;
        around.alpha *= style.opacity;
        if style.position == Position::Sticky
            && around.hold == Hold::None
            && around.clip.is_none()
            && let Some(edge) = style.inset[0].get(None)
        {
            let last = around.bottom - area.height;
            around.hold = Hold::Top { edge, own: y, last };
        }
        around.bottom = area.bottom() - fragment.border[2] - fragment.padding[2];
        self.place(block.node, area, around.hold);
        self.own(fragment, area, around, behind);
        if style.is_clipped() {
            let border = fragment.border;
            let inner = Area::new(
                x + border[3],
                y + border[0],
                area.width - border[1] - border[3],
                area.height - border[0] - border[2],
            );
            let own = Clip {
                area: inner,
                corners: less(corners(style, area), border),
            };
            around.clip = Some(match around.clip {
                None => own,
                Some(outer) => {
                    let both = outer.area.overlap(&own.area);
                    let has_own = own.corners != Corners::default();
                    Clip {
                        area: both,
                        // One of them has to do, and only if it still fits.
                        corners: if has_own && both == own.area {
                            own.corners
                        } else if both == outer.area {
                            outer.corners
                        } else {
                            Corners::default()
                        },
                    }
                }
            });
        }
        around.is_member = matches!(
            style.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
        );
        for piece in &fragment.pieces {
            let place = (x + piece.x, y + piece.y);
            match &piece.what {
                What::Box(inner) => self.add(inner, place, around, target, depth + 1),
                What::Text {
                    item,
                    range,
                    width,
                    is_right_to_left,
                    has_dots,
                } => {
                    let height = item.style.text.font().line_height();
                    let area = Area::new(place.0, place.1, *width, height);
                    self.place(Some(item.node), area, around.hold);
                    if !item.style.text.is_visible {
                        continue;
                    }
                    let shape = Shape::Text {
                        item: item.clone(),
                        range: range.clone(),
                        is_right_to_left: *is_right_to_left,
                        has_dots: *has_dots,
                    };
                    let item = self.item(area, around, Some(item.node), &item.style, shape);
                    self.push((target.group, target.flow), item);
                }
                What::Back(id, width, height, ends) => {
                    let block = &self.boxes[*id];
                    let border = [0, 1, 2, 3].map(|side| block.style.border[side].size());
                    let area = Area::new(place.0, place.1, *width, *height);
                    let shape = Shape::Box(border, *ends);
                    self.place(block.node, area, around.hold);
                    if block.style.text.is_visible {
                        let item = self.item(area, around, block.node, &block.style, shape);
                        self.push((target.group, target.flow), item);
                    }
                }
                What::Bullet(id, bullet) => {
                    let block = &self.boxes[*id];
                    let font = block.style.text.font();
                    let area = Area::new(place.0, place.1, font.size, font.line_height());
                    let shape = Shape::Bullet(bullet.clone());
                    if block.style.text.is_visible {
                        let item = self.item(area, around, block.node, &block.style, shape);
                        self.push((target.group, target.flow), item);
                    }
                }
            }
        }
    }

    /// Remembers where an element is. It can be in several lines.
    fn place(&mut self, node: Option<Id>, area: Area, hold: Hold) {
        let Some(node) = node else {
            return;
        };
        let known = self.areas.entry(node).or_insert((area, hold));
        known.0 = around_both(known.0, area);
    }

    fn item(
        &self,
        area: Area,
        around: Around,
        node: Option<Id>,
        style: &Arc<Style>,
        shape: Shape,
    ) -> Item {
        Item {
            area,
            clip: around.clip,
            alpha: round(around.alpha.clamp(0.0, 1.0) * 256.0) as u32,
            hold: around.hold,
            node: node.filter(|_| style.text.takes_clicks),
            style: style.clone(),
            shape,
        }
    }

    /// Adds what a box draws itself.
    fn own(&mut self, fragment: &Fragment, area: Area, around: Around, target: (usize, usize)) {
        let block = &self.boxes[fragment.of];
        let style = &block.style;
        if !style.text.is_visible {
            return;
        }
        let shape = Shape::Box(fragment.border, (true, true));
        let mut item = self.item(area, around, block.node, style, shape);
        if self.page == Some(fragment.of) {
            // This is behind everything already.
            let mut plain = (**style).clone();
            plain.back_color = crate::css::color::Paint::Color(crate::css::color::NOTHING);
            plain.backs.clear();
            item.style = Arc::new(plain);
        }
        self.push(target, item);
        let Kind::Thing(thing) = &block.kind else {
            return;
        };
        let edge = |side: usize| fragment.border[side] + fragment.padding[side];
        let inner = Area::new(
            area.x + edge(3),
            area.y + edge(0),
            area.width - edge(1) - edge(3),
            area.height - edge(0) - edge(2),
        );
        let shape = match thing {
            Thing::Picture(address) => Shape::Picture(address.clone()),
            Thing::Field(node) => Shape::Field(*node),
            Thing::Drawing(node) => Shape::Drawing(*node),
            Thing::Sound(node) => Shape::Sound(*node),
            Thing::Film(node) => Shape::Film(*node),
            Thing::Empty => return,
        };
        let mut around = around;
        let round = corners(style, area);
        if round != Corners::default() && around.clip.is_none() {
            around.clip = Some(Clip {
                area,
                corners: round,
            });
        }
        let item = self.item(inner, around, block.node, style, shape);
        self.push(target, item);
    }

    /// Takes everything out of a group, in the right order.
    fn empty(&mut self, group: usize, to: &mut Vec<Item>) {
        let mut parts = core::mem::take(&mut self.groups[group].parts);
        parts.sort_by_key(|(rank, _)| *rank);
        for entry in parts.into_iter().flat_map(|(_, entries)| entries) {
            match entry {
                Entry::Item(item) => to.push(item),
                Entry::Group(group) => self.empty(group, to),
            }
        }
    }
}

/// The smallest area with both in it.
pub fn around_both(one: Area, two: Area) -> Area {
    let (x, y) = (one.x.min(two.x), one.y.min(two.y));
    let (right, bottom) = (one.right().max(two.right()), one.bottom().max(two.bottom()));
    Area::new(x, y, right - x, bottom - y)
}

/// The corners inside of a border.
fn less(corners: Corners, border: [i32; 4]) -> Corners {
    let inner =
        |radius: i32, one: usize, two: usize| (radius - border[one].max(border[two])).max(0);
    Corners {
        top_left: inner(corners.top_left, 0, 3),
        top_right: inner(corners.top_right, 0, 1),
        bottom_right: inner(corners.bottom_right, 2, 1),
        bottom_left: inner(corners.bottom_left, 2, 3),
    }
}

impl List {
    /// The element at a place in the window, on top of all others there.
    pub fn node_at(&self, x: i32, y: i32, scroll: i32) -> Option<Id> {
        let item = self.items.iter().rev().find(|item| {
            let y = y + scroll - item.hold.shift(scroll);
            item.node.is_some()
                && item.area.contains(x, y)
                && item.clip.is_none_or(|clip| clip.area.contains(x, y))
        });
        item?.node
    }

    /// Where an element is, with everything that it has in several lines.
    pub fn area_of(&self, node: Id) -> Option<&Item> {
        self.items.iter().find(|item| item.node == Some(node))
    }
}

/// Where a box is after its rules made it smaller or larger.
fn scaled(style: &Style, area: Area) -> Area {
    let scale = |start: i32, size: i32, origin: i32, factor: f32| {
        let new = (size as f32 * factor + 0.5) as i32;
        (start + origin - (origin as f32 * factor + 0.5) as i32, new)
    };
    let (across, down) = &style.origin;
    let (x, width) = scale(
        area.x,
        area.width,
        across.or_zero(area.width),
        style.scale.0,
    );
    let (y, height) = scale(
        area.y,
        area.height,
        down.or_zero(area.height),
        style.scale.1,
    );
    Area::new(x, y, width, height)
}
