//! Decides where everything on a page goes. Each box becomes a fragment, which has a
//! size and pieces inside. All places count from the corner of the fragment around.

mod blocks;
pub mod boxes;
mod flex;
mod floats;
mod grid;
mod lines;
mod loose;
mod order;
mod table;
mod things;
mod tracks;
mod widths;

use crate::css::style::{Display, Side, Style};
use crate::css::values::Length;
use crate::pages::tree::Tree;
use alloc::rc::Rc;
use alloc::vec::Vec;
use boxes::{Block, BoxId, Bullet, Kind, Pictures, TextItem};
use core::ops::Range;
use floats::Floats;

/// A box with a size. The size is the one with its border.
#[derive(Debug, Default)]
pub struct Fragment {
    pub of: BoxId,
    pub width: i32,
    pub height: i32,
    /// Top, right, bottom and left.
    pub border: [i32; 4],
    pub padding: [i32; 4],
    pub pieces: Vec<Piece>,
    /// How far down the first and the last line of text stand.
    baselines: Option<(i32, i32)>,
    /// What the next box below has to keep away.
    end: Margin,
    /// It has no height, and the margins above and below touch.
    is_through: bool,
    /// Boxes that a box further out gives a place.
    loose: Vec<Loose>,
}

#[derive(Debug)]
pub struct Piece {
    pub x: i32,
    pub y: i32,
    pub what: What,
}

#[derive(Debug)]
pub enum What {
    Box(Rc<Fragment>),
    /// Text of one line, whose letters start here at the top left.
    Text {
        item: Rc<TextItem>,
        range: Range<usize>,
        width: i32,
        is_right_to_left: bool,
        /// There was more than fits.
        has_dots: bool,
    },
    /// What is behind an element in a line: which one, how large, and whether it
    /// starts and ends here.
    Back(BoxId, i32, i32, (bool, bool)),
    /// In front of an entry of a list.
    Bullet(BoxId, Bullet),
}

/// A box that is waiting for its place, and where it would be without rules.
#[derive(Clone, Copy, Debug)]
struct Loose {
    id: BoxId,
    x: i32,
    y: i32,
}

/// Several margins that touch: only the largest one counts, and the most negative.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Margin(i32, i32);

impl Margin {
    fn new(size: i32) -> Self {
        Self(size.max(0), size.min(0))
    }

    fn with(self, other: Self) -> Self {
        Self(self.0.max(other.0), self.1.min(other.1))
    }

    fn size(self) -> i32 {
        self.0 + self.1
    }
}

/// How much room a box has.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Space {
    /// With the margins of the box.
    width: i32,
    /// Only if it does not depend on what is in there.
    height: Option<i32>,
    /// The box is only as wide as its content.
    is_fit: bool,
    /// Sizes that are decided already, with the border.
    force: (Option<i32>, Option<i32>),
    /// Its margins may touch those around, and it shares what floats there.
    is_shared: bool,
}

impl Space {
    fn new(width: i32, height: Option<i32>) -> Self {
        Self {
            width,
            height,
            is_fit: false,
            force: (None, None),
            is_shared: false,
        }
    }

    fn fit(width: i32, height: Option<i32>) -> Self {
        Self {
            is_fit: true,
            ..Self::new(width, height)
        }
    }

    fn forced(self, width: Option<i32>, height: Option<i32>) -> Self {
        Self {
            force: (width, height),
            ..self
        }
    }
}

/// What is in a box, before the box has a height.
#[derive(Default)]
struct Content {
    pieces: Vec<Piece>,
    height: i32,
    baselines: Option<(i32, i32)>,
    end: Margin,
    loose: Vec<Loose>,
    is_empty: bool,
    /// If boxes start on the right, how far that is.
    from_right: Option<i32>,
}

impl Content {
    /// For boxes next to each other, which start on the side where text starts.
    fn sided(style: &Style, width: i32) -> Self {
        Self {
            from_right: style.text.is_right_to_left.then_some(width),
            ..Self::default()
        }
    }

    /// Adds a box, and takes over those in it that have no place yet.
    fn put(&mut self, x: i32, y: i32, shift: (i32, i32), fragment: Rc<Fragment>) {
        let x = self
            .from_right
            .map_or(x, |width| width - x - fragment.width);
        let moved = fragment.loose.iter().map(|loose| Loose {
            x: loose.x + x,
            y: loose.y + y,
            ..*loose
        });
        self.loose.extend(moved);
        self.pieces.push(Piece {
            x: x + shift.0,
            y: y + shift.1,
            what: What::Box(fragment),
        });
    }

    fn add_baselines(&mut self, y: i32, baselines: Option<(i32, i32)>) {
        if let Some((first, last)) = baselines {
            let first = self.baselines.map_or(y + first, |(first, _)| first);
            self.baselines = Some((first, y + last));
        }
    }
}

/// Everything at its place.
pub struct Page {
    pub root: Rc<Fragment>,
    /// These stay where they are in the window, whatever gets scrolled.
    pub fixed: Vec<Piece>,
    /// With everything that sticks out.
    pub width: i32,
    pub height: i32,
}

pub struct Flow<'a> {
    boxes: &'a [Block],
    tree: &'a Tree,
    pictures: &'a dyn Pictures,
    window: (i32, i32),
    /// What each box looked like in which space.
    known: Vec<Vec<(Space, Rc<Fragment>)>>,
    /// How narrow and how wide each box can be.
    ranges: Vec<Option<(i32, i32)>>,
}

/// How many spaces to remember for each box.
const MOST_KNOWN: usize = 6;

impl<'a> Flow<'a> {
    pub fn new(
        boxes: &'a [Block],
        tree: &'a Tree,
        pictures: &'a dyn Pictures,
        window: (i32, i32),
    ) -> Self {
        Self {
            boxes,
            tree,
            pictures,
            window,
            known: boxes.iter().map(|_| Vec::new()).collect(),
            ranges: boxes.iter().map(|_| None).collect(),
        }
    }

    /// Gives everything a place.
    pub fn page(&mut self, root: BoxId) -> Page {
        let (width, height) = self.window;
        let mut root = self.layout(root, Space::new(width, Some(height)));
        let mut waiting = root.loose.clone();
        let mut fixed = Vec::new();
        let mut others = Vec::new();
        while let Some(loose) = waiting.pop() {
            let is_fixed = self.is_fixed(loose.id);
            let mut content = Content::default();
            self.put_loose(loose, (0, 0, width, height), &mut content);
            waiting.append(&mut content.loose);
            let to = if is_fixed { &mut fixed } else { &mut others };
            to.append(&mut content.pieces);
        }
        if !others.is_empty() {
            others.reverse();
            root = Rc::new(Fragment {
                of: root.of,
                width: root.width,
                height: root.height,
                border: root.border,
                padding: root.padding,
                pieces: Vec::from([Piece {
                    x: 0,
                    y: 0,
                    what: What::Box(root),
                }])
                .into_iter()
                .chain(others)
                .collect(),
                ..Fragment::default()
            });
        }
        fixed.reverse();
        let reach = self.reach(&root, 0);
        Page {
            root,
            fixed,
            width: reach.0.max(width),
            height: reach.1,
        }
    }

    /// How far a box and everything that sticks out of it goes.
    fn reach(&self, fragment: &Fragment, depth: usize) -> (i32, i32) {
        let mut reach = (fragment.width, fragment.height);
        let style = self.style(fragment.of);
        // A page can be a box around another one with the same number.
        let is_clipped = style.is_clipped() && depth > 0;
        if is_clipped || style.is_gone {
            return reach;
        }
        for piece in &fragment.pieces {
            let (width, height) = match &piece.what {
                What::Box(inner) => self.reach(inner, depth + 1),
                What::Text { width, .. } => (*width, 0),
                _ => continue,
            };
            reach = (
                reach.0.max(piece.x + width),
                reach.1.max(piece.y.saturating_add(height)),
            );
        }
        reach
    }

    fn style(&self, id: BoxId) -> &'a Style {
        &self.boxes[id].style
    }

    /// Lays out a box that has nothing to do with what floats around it.
    fn layout(&mut self, id: BoxId, space: Space) -> Rc<Fragment> {
        if let Some(known) = self.find_known(id, space) {
            return known;
        }
        let fragment = Rc::new(self.make(id, space, &mut Floats::default(), (0, 0)));
        self.remember(id, space, &fragment);
        fragment
    }

    /// The same for a box in the normal flow. `origin` is where its border starts,
    /// from where the places of floating boxes count.
    fn layout_in(
        &mut self,
        id: BoxId,
        space: Space,
        floats: &mut Floats,
        origin: (i32, i32),
    ) -> Rc<Fragment> {
        if !floats.is_empty() {
            return Rc::new(self.make(id, space, floats, origin));
        }
        if let Some(known) = self.find_known(id, space) {
            return known;
        }
        let fragment = Rc::new(self.make(id, space, floats, origin));
        if floats.is_empty() {
            self.remember(id, space, &fragment);
        }
        fragment
    }

    fn find_known(&self, id: BoxId, space: Space) -> Option<Rc<Fragment>> {
        let known = self.known[id].iter().find(|(other, _)| *other == space);
        known.map(|(_, fragment)| fragment.clone())
    }

    fn remember(&mut self, id: BoxId, space: Space, fragment: &Rc<Fragment>) {
        let known = &mut self.known[id];
        if known.len() == MOST_KNOWN {
            known.remove(0);
        }
        known.push((space, fragment.clone()));
    }

    fn make(
        &mut self,
        id: BoxId,
        space: Space,
        floats: &mut Floats,
        origin: (i32, i32),
    ) -> Fragment {
        let block = &self.boxes[id];
        let style = &*block.style;
        if let Kind::Thing(thing) = &block.kind {
            return self.thing(id, thing, space);
        }
        let width = self.width_of(id, space);
        let (border, padding) = self.edges(id, space.width);
        let edge = |side: usize| border[side] + padding[side];
        let (top, left) = (edge(0), edge(3));
        let (around_x, around_y) = (left + edge(1), top + edge(2));
        let inner = (width - around_x).max(0);
        let fixed = self.height_of(id, space, width - around_x);
        let inner_height = fixed.map(|height| (height - around_y).max(0));
        let origin = (origin.0 + left, origin.1 + top);
        let mut content = match &block.kind {
            Kind::Blocks(children) => {
                let joins = space.is_shared && top == 0;
                let room = (inner, inner_height);
                self.blocks(style, children, room, floats, origin, joins)
            }
            Kind::Lines(items) => self.lines(id, items, inner, floats, origin),
            Kind::Flex(children) => self.flex(id, children, inner, inner_height),
            Kind::Grid(children) => self.grid(style, children, inner, inner_height),
            Kind::Table(children) => self.table(id, children, inner, inner_height),
            Kind::Thing(_) => Content::default(),
        };
        let own_end = Margin::new(style.margin[2].or_zero(space.width));
        let mut end = own_end;
        if !space.is_shared {
            // Whatever floats inside stays inside.
            let bottom = floats.bottom() - origin.1;
            content.height = (content.height + content.end.size()).max(bottom);
        } else if edge(2) == 0 && fixed.is_none() {
            end = end.with(content.end);
        } else {
            content.height += content.end.size();
        }
        let natural = content.height.max(0) + around_y;
        let wanted = match fixed {
            // Boxes that someone could scroll show everything instead.
            Some(height) if style.overflow.1 == crate::css::style::Overflow::Scroll => {
                height.max(natural)
            }
            Some(height) => height,
            None => natural,
        };
        let height = if space.force.1.is_some() {
            wanted
        } else {
            self.limit_height(id, wanted, space.height, around_y)
        };
        let down = if height > natural {
            let spare = height - natural;
            match (&style.display, &style.vertical_align) {
                _ if block.is_button => spare / 2,
                (Display::Cell, crate::css::style::VerticalAlign::Middle) => spare / 2,
                (Display::Cell, crate::css::style::VerticalAlign::Bottom) => spare,
                _ => 0,
            }
        } else {
            0
        };
        let down = down + top;
        for piece in &mut content.pieces {
            piece.x += left;
            piece.y += down;
        }
        for loose in &mut content.loose {
            loose.x += left;
            loose.y += down;
        }
        let move_down = |(first, last)| (first + down, last + down);
        let mut fragment = Fragment {
            of: id,
            width,
            height,
            border,
            padding,
            pieces: content.pieces,
            baselines: content.baselines.map(move_down),
            end,
            is_through: space.is_shared && height == 0 && content.is_empty,
            loose: content.loose,
        };
        if let Some(bullet) = &block.bullet {
            self.put_bullet(&mut fragment, style, bullet);
        }
        if style.holds_loose() {
            self.settle(&mut fragment);
        }
        fragment
    }

    fn put_bullet(&self, fragment: &mut Fragment, style: &Style, bullet: &Bullet) {
        let font = style.text.font();
        let first = fragment.baselines.map_or_else(
            || fragment.border[0] + fragment.padding[0] + font.ascent(),
            |(first, _)| first,
        );
        let width = match bullet {
            Bullet::Text(text) => uno::text::width(font, text) + style.text.font().size / 3,
            Bullet::Shape(_) => font.size,
        };
        // It goes right in front of the text, wherever that starts.
        let left = fragment.border[3] + fragment.padding[3];
        let start = fragment.pieces.iter().find_map(|piece| match piece.what {
            What::Text { .. } => Some(piece.x),
            _ => None,
        });
        let x = if style.text.is_right_to_left {
            fragment.width - fragment.border[1] - fragment.padding[1] + font.size / 3
        } else {
            start.unwrap_or(left) - width
        };
        fragment.pieces.push(Piece {
            x,
            y: first - font.ascent(),
            what: What::Bullet(fragment.of, bullet.clone()),
        });
    }

    /// The widths of the border and of the padding.
    fn edges(&self, id: BoxId, room: i32) -> ([i32; 4], [i32; 4]) {
        let style = self.style(id);
        let border = [0, 1, 2, 3].map(|side| style.border[side].size());
        let padding = [0, 1, 2, 3].map(|side| style.padding[side].or_zero(room).max(0));
        (border, padding)
    }

    /// The numbers of the sides where boxes next to each other start and end.
    fn sides(&self, style: &Style) -> (usize, usize) {
        if style.text.is_right_to_left {
            (1, 3)
        } else {
            (3, 1)
        }
    }

    /// The margins, where automatic ones are zero.
    fn margins(&self, id: BoxId, room: i32) -> [i32; 4] {
        [0, 1, 2, 3].map(|side| self.style(id).margin[side].or_zero(room))
    }

    /// The width with the border.
    fn width_of(&mut self, id: BoxId, space: Space) -> i32 {
        if let Some(width) = space.force.0 {
            return width;
        }
        let style = self.style(id);
        let (border, padding) = self.edges(id, space.width);
        let around = border[1] + border[3] + padding[1] + padding[3];
        let more = if style.is_border_box { 0 } else { around };
        let margins = self.margins(id, space.width);
        let room = space.width - margins[1] - margins[3];
        let is_fit = space.is_fit || matches!(style.display, Display::Table | Display::InlineTable);
        // Ranges have the margins as they are without knowing the room.
        let beside = self.margins(id, 0);
        let beside = beside[1] + beside[3];
        let mut size = |length: &Length| match length {
            Length::Auto if !is_fit => room,
            Length::Auto | Length::Fit => {
                let (least, most) = self.range(id);
                (most - beside).min(room).max(least - beside)
            }
            Length::Least => self.range(id).0 - beside,
            Length::Most => self.range(id).1 - beside,
            length => length.or_zero(space.width) + more,
        };
        let mut width = size(&style.width);
        if style.width.is_auto()
            && let (Some(aspect), Some(height)) = (style.aspect, style.height.get(space.height))
        {
            width = (height as f32 * aspect) as i32 + more;
        }
        if !style.most.0.is_auto() {
            width = width.min(size(&style.most.0));
        }
        if !style.least.0.is_auto() {
            width = width.max(size(&style.least.0));
        }
        width.max(around)
    }

    /// The height with the border, if the content does not decide.
    fn height_of(&self, id: BoxId, space: Space, inner: i32) -> Option<i32> {
        if let Some(height) = space.force.1 {
            return Some(height);
        }
        let style = self.style(id);
        let (border, padding) = self.edges(id, space.width);
        let around = border[0] + border[2] + padding[0] + padding[2];
        let more = if style.is_border_box { 0 } else { around };
        if let Some(height) = style.height.get(space.height) {
            let height = (height + more).max(around);
            return Some(self.limit_height(id, height, space.height, around));
        }
        let aspect = style.aspect.filter(|aspect| *aspect > 0.0)?;
        Some((inner as f32 / aspect) as i32 + around)
    }

    fn limit_height(&self, id: BoxId, height: i32, room: Option<i32>, around: i32) -> i32 {
        let style = self.style(id);
        let more = if style.is_border_box { 0 } else { around };
        let limit = |length: &Length| length.get(room).map(|limit| (limit + more).max(around));
        let height = limit(&style.most.1).map_or(height, |most| height.min(most));
        limit(&style.least.1).map_or(height, |least| height.max(least))
    }

    /// How far rules move a box away from its place, which keeps its room.
    fn shift(&self, id: BoxId, size: (i32, i32), room: (i32, Option<i32>)) -> (i32, i32) {
        let style = self.style(id);
        let mut shift = (0, 0);
        if style.position == crate::css::style::Position::Relative {
            let [top, right, bottom, left] = &style.inset;
            let across = left.get(Some(room.0));
            let across = across.or_else(|| right.get(Some(room.0)).map(|right| -right));
            let down = top.get(room.1);
            let down = down.or_else(|| bottom.get(room.1).map(|bottom| -bottom));
            shift = (across.unwrap_or(0), down.unwrap_or(0));
        }
        if style.is_moved() {
            shift.0 += style.moved.0.or_zero(size.0);
            shift.1 += style.moved.1.or_zero(size.1);
        }
        shift
    }

    /// Does nothing around a box matter for what is in it?
    fn is_separate(&self, id: BoxId) -> bool {
        let block = &self.boxes[id];
        let style = &*block.style;
        !matches!(block.kind, Kind::Blocks(_) | Kind::Lines(_))
            || !matches!(
                style.display,
                Display::Block | Display::ListItem | Display::Inline
            )
            || style.is_clipped()
            || style.float != Side::None
            || style.is_loose()
    }
}
