//! Boxes in a row or a column that share the room that is left.

use super::boxes::{BoxId, Kind};
use super::{Content, Flow, Fragment, Loose, Space};
use crate::css::style::{Align, Style};
use crate::css::values::Length;
use alloc::rc::Rc;
use alloc::vec::Vec;

struct Member {
    id: BoxId,
    /// Before it grows or shrinks, and the limits for that.
    base: i32,
    least: i32,
    most: i32,
    /// How long it is in the end.
    main: i32,
    is_done: bool,
    /// The margins along the row, and those across.
    along: (i32, i32),
    across: (i32, i32),
    fragment: Option<Rc<Fragment>>,
}

impl Member {
    fn wanted(&self) -> i32 {
        self.base.min(self.most).max(self.least)
    }

    fn margins(&self) -> i32 {
        self.along.0 + self.along.1
    }

    fn cross(&self, is_row: bool) -> i32 {
        let size = self.fragment.as_ref().map_or(0, |fragment| {
            if is_row {
                fragment.height
            } else {
                fragment.width
            }
        });
        size + self.across.0 + self.across.1
    }
}

/// Where the first one starts, and how much more is between two of them.
pub fn spread(align: Align, free: i32, count: i32) -> (i32, i32) {
    let count = count.max(1);
    match align {
        Align::End => (free, 0),
        Align::Center => (free / 2, 0),
        Align::SpaceBetween if count > 1 && free > 0 => (0, free / (count - 1)),
        Align::SpaceAround if free > 0 => (free / count / 2, free / count),
        Align::SpaceEvenly if free > 0 => (free / (count + 1), free / (count + 1)),
        _ => (0, 0),
    }
}

impl Flow<'_> {
    pub(super) fn flex(
        &mut self,
        id: BoxId,
        children: &[BoxId],
        width: i32,
        height: Option<i32>,
    ) -> Content {
        let style = self.style(id);
        let is_row = !style.flex_column;
        let mut content = Content::sided(style, width);
        let sides = self.sides(style);
        // How high it is at least, from which the content can profit, too.
        let (border, padding) = self.edges(id, width);
        let mut least_height = style.least.1.get(None).unwrap_or(0);
        if style.is_border_box {
            least_height -= border[0] + border[2] + padding[0] + padding[2];
        }
        let mut members = Vec::new();
        for &child in children {
            if self.style(child).is_loose() {
                content.loose.push(Loose {
                    id: child,
                    x: content.from_right.unwrap_or(0),
                    y: 0,
                });
            } else {
                members.push(self.member(child, is_row, sides, width, height));
            }
        }
        members.sort_by_key(|member| self.style(member.id).order);
        let (gap, line_gap) = (
            style.gap.0.or_zero(width),
            style.gap.1.get(height).unwrap_or(0),
        );
        let (gap, line_gap) = if is_row {
            (gap, line_gap)
        } else {
            (line_gap, gap)
        };
        let room = if is_row { Some(width) } else { height };
        let mut lines: Vec<Vec<Member>> = Vec::new();
        let mut used = 0;
        for member in members {
            let size = member.wanted() + member.margins();
            let is_full = room.is_some_and(|room| used + gap + size > room);
            match lines.last_mut() {
                Some(line) if !(style.flex_wrap && is_full) => {
                    line.push(member);
                    used += gap + size;
                }
                _ => {
                    lines.push(Vec::from([member]));
                    used = size;
                }
            }
        }
        let mut longest = 0;
        let is_single = lines.len() == 1 && !style.flex_wrap;
        for line in &mut lines {
            let gaps = gap * (line.len() as i32 - 1);
            let total: i32 = line.iter().map(|one| one.wanted() + one.margins()).sum();
            let room = room.unwrap_or_else(|| (total + gaps).max(least_height));
            self.share(line, room - gaps);
            let used: i32 = line.iter().map(|one| one.main + one.margins()).sum();
            longest = longest.max(used + gaps);
            for member in line {
                let fragment = self.lay_member(member, style, (width, height), is_row, None);
                member.fragment = Some(fragment);
            }
        }
        let main_room = room.unwrap_or(longest.max(least_height));
        // How wide each line is across.
        let mut sizes: Vec<(i32, i32)> = lines
            .iter()
            .map(|line| self.line_size(line, style, is_row))
            .collect();
        let cross_room = if is_row { height } else { Some(width) };
        let total = sizes.iter().map(|size| size.0).sum::<i32>()
            + line_gap * (sizes.len() as i32 - 1).max(0);
        let least = if is_row { least_height } else { 0 };
        let cross_room = cross_room.unwrap_or(total.max(least));
        let (mut start, mut between) = (0, 0);
        if is_single {
            sizes[0].0 = cross_room;
        } else if !sizes.is_empty() {
            let free = cross_room - total;
            if matches!(style.align_content, Align::Normal | Align::Stretch) && free > 0 {
                let more = free / sizes.len() as i32;
                sizes.iter_mut().for_each(|size| size.0 += more);
            } else {
                (start, between) = spread(style.align_content, free, sizes.len() as i32);
            }
        }
        if style.wrap_reverse {
            lines.reverse();
            sizes.reverse();
        }
        let mut cross = start;
        for (mut line, (size, base)) in lines.into_iter().zip(sizes) {
            self.put_line(
                &mut line,
                style,
                (width, height),
                is_row,
                (main_room, gap),
                (cross, size, base),
                &mut content,
            );
            cross += size + line_gap + between;
        }
        let whole = (cross - line_gap - between - start).max(0);
        content.height = if is_row { whole.max(total) } else { longest };
        content
    }

    fn member(
        &mut self,
        id: BoxId,
        is_row: bool,
        (start, end): (usize, usize),
        width: i32,
        height: Option<i32>,
    ) -> Member {
        let style = self.style(id);
        let margins = self.margins(id, width);
        let (border, padding) = self.edges(id, width);
        let is_thing = matches!(self.boxes[id].kind, Kind::Thing(_));
        let around = if is_row {
            border[1] + border[3] + padding[1] + padding[3]
        } else {
            border[0] + border[2] + padding[0] + padding[2]
        };
        let more = if style.is_border_box { 0 } else { around };
        let room = if is_row { Some(width) } else { height };
        let exact = |length: &Length| length.get(room).map(|size| (size + more).max(around));
        let (own, least, most) = if is_row {
            (&style.width, &style.least.0, &style.most.0)
        } else {
            (&style.height, &style.least.1, &style.most.1)
        };
        let own = exact(own);
        let basis = exact(&style.basis).or(own);
        let mut natural = None;
        let mut content = |flow: &mut Self| {
            *natural.get_or_insert_with(|| {
                if is_row {
                    let (narrow, wide) = flow.range(id);
                    let beside = margins[1] + margins[3];
                    (narrow - beside, wide - beside)
                } else {
                    let space = flow.member_space(id, width, height, false);
                    let size = flow.layout(id, space).height;
                    (size, size)
                }
            })
        };
        let base = match (basis, is_row, &style.basis) {
            (Some(basis), ..) => basis,
            (None, true, Length::Least) => content(self).0,
            _ => content(self).1,
        };
        let limit = exact(least);
        let least = match limit {
            Some(least) => least,
            None if style.is_clipped() => around,
            None if is_thing && own.is_some() => own.unwrap_or(0),
            None => {
                let least = content(self).0;
                own.map_or(least, |own| least.min(own))
            }
        };
        let (along, across) = if is_row {
            ((margins[start], margins[end]), (margins[0], margins[2]))
        } else {
            ((margins[0], margins[2]), (margins[start], margins[end]))
        };
        let most = exact(most).unwrap_or(i32::MAX);
        Member {
            id,
            base,
            // A limit that a page sets for the size also counts for the content.
            least: if limit.is_none() {
                least.min(most)
            } else {
                least
            },
            most,
            main: 0,
            is_done: false,
            along,
            across,
            fragment: None,
        }
    }

    fn align_of(&self, id: BoxId, around: &Style) -> Align {
        match self.style(id).align_self {
            Align::Normal => match around.align_items {
                Align::Normal => Align::Stretch,
                align => align,
            },
            align => align,
        }
    }

    /// The room of something in a column.
    fn member_space(
        &self,
        id: BoxId,
        width: i32,
        height: Option<i32>,
        is_stretched: bool,
    ) -> Space {
        let style = self.style(id);
        let has_auto = style.margin[1].is_auto() || style.margin[3].is_auto();
        if is_stretched && !has_auto {
            let is_thing = matches!(self.boxes[id].kind, Kind::Thing(_));
            let margins = self.margins(id, width);
            let force = (is_thing && style.width.is_auto())
                .then(|| (width - margins[1] - margins[3]).max(0));
            Space::new(width, height).forced(force, None)
        } else {
            Space::fit(width, height)
        }
    }

    /// Lets the boxes of a line grow or shrink until they fill it.
    fn share(&self, line: &mut [Member], room: i32) {
        let total: i32 = line.iter().map(|one| one.wanted() + one.margins()).sum();
        let grows = total < room;
        for member in &mut *line {
            let style = self.style(member.id);
            let factor = if grows { style.grow } else { style.shrink };
            let is_past = if grows {
                member.base > member.wanted()
            } else {
                member.base < member.wanted()
            };
            member.main = member.wanted();
            member.is_done = factor == 0.0 || is_past;
        }
        while line.iter().any(|member| !member.is_done) {
            let mut free = room;
            let mut factors = 0.0;
            for member in &*line {
                let style = self.style(member.id);
                if member.is_done {
                    free -= member.main + member.margins();
                } else {
                    free -= member.base + member.margins();
                    factors += if grows {
                        style.grow
                    } else {
                        style.shrink * member.base.max(1) as f32
                    };
                }
            }
            let mut left = free as f32;
            if grows && factors < 1.0 {
                left *= factors;
            }
            if (grows && free < 0) || (!grows && free > 0) {
                left = 0.0;
            }
            let mut wrong = 0;
            let mut rest = 0.0;
            for member in line.iter_mut().filter(|member| !member.is_done) {
                let style = self.style(member.id);
                let factor = if grows {
                    style.grow
                } else {
                    style.shrink * member.base.max(1) as f32
                };
                let part = left * factor / factors.max(0.0001) + rest;
                let whole = crate::css::math::round(part);
                rest = part - whole as f32;
                let wanted = member.base + whole;
                member.main = wanted.min(member.most).max(member.least);
                wrong += member.main - wanted;
            }
            // Those at their limit stay there, and the others share the rest.
            for member in line.iter_mut().filter(|member| !member.is_done) {
                member.is_done = wrong == 0
                    || (wrong > 0 && member.main == member.least)
                    || (wrong < 0 && member.main == member.most);
            }
            if wrong != 0 && !line.iter().any(|member| member.is_done) {
                break;
            }
        }
    }

    fn lay_member(
        &mut self,
        member: &Member,
        around: &Style,
        room: (i32, Option<i32>),
        is_row: bool,
        cross: Option<i32>,
    ) -> Rc<Fragment> {
        let is_stretched = self.align_of(member.id, around) == Align::Stretch;
        let space = if is_row {
            Space::new(member.main + member.margins(), room.1).forced(Some(member.main), cross)
        } else {
            let space = self.member_space(member.id, room.0, room.1, is_stretched);
            space.forced(space.force.0, Some(member.main))
        };
        self.layout(member.id, space)
    }

    /// How wide a line is across, and how far down the text in it stands.
    fn line_size(&self, line: &[Member], around: &Style, is_row: bool) -> (i32, i32) {
        let mut size = 0;
        let (mut above, mut below) = (0, 0);
        for member in line {
            let own = member.cross(is_row);
            if is_row && self.align_of(member.id, around) == Align::Baseline {
                let base = member.across.0 + self.base_of(member);
                above = above.max(base);
                below = below.max(own - base);
            } else {
                size = size.max(own);
            }
        }
        (size.max(above + below), above)
    }

    fn base_of(&self, member: &Member) -> i32 {
        member.fragment.as_ref().map_or(0, |fragment| {
            fragment
                .baselines
                .map_or(fragment.height, |(first, _)| first)
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each line has its own place and size"
    )]
    fn put_line(
        &mut self,
        line: &mut [Member],
        around: &Style,
        room: (i32, Option<i32>),
        is_row: bool,
        (main_room, gap): (i32, i32),
        (cross, size, base): (i32, i32, i32),
        content: &mut Content,
    ) {
        let count = line.len() as i32;
        let used: i32 = line.iter().map(|one| one.main + one.margins()).sum();
        let free = main_room - used - gap * (count - 1);
        let sides = self.sides(around);
        let (first, last) = if is_row { sides } else { (0, 2) };
        let autos = line.iter().map(|member| {
            let margin = &self.style(member.id).margin;
            i32::from(margin[first].is_auto()) + i32::from(margin[last].is_auto())
        });
        let autos: i32 = autos.sum();
        let each = if autos > 0 { free.max(0) / autos } else { 0 };
        let mut justify = around.justify_content;
        if around.flex_reverse {
            line.reverse();
            justify = match justify {
                Align::End => Align::Start,
                Align::Normal | Align::Start | Align::Stretch => Align::End,
                other => other,
            };
        }
        let (mut main, between) = if autos > 0 {
            (0, 0)
        } else {
            spread(justify, free, count)
        };
        for member in line {
            let id = member.id;
            let style = self.style(id);
            let align = self.align_of(id, around);
            let (before, after) = if is_row { (0, 2) } else { sides };
            let (is_before, is_after) = (
                style.margin[before].is_auto(),
                style.margin[after].is_auto(),
            );
            let around_it = member.across.0 + member.across.1;
            if is_row
                && align == Align::Stretch
                && style.height.is_auto()
                && !is_before
                && !is_after
            {
                let (border, padding) = self.edges(id, room.0);
                let edges = border[0] + border[2] + padding[0] + padding[2];
                let wanted = self.limit_height(id, size - around_it, room.1, edges);
                let known = member
                    .fragment
                    .as_ref()
                    .map_or(0, |fragment| fragment.height);
                if wanted > known || matches!(self.boxes[id].kind, Kind::Thing(_)) {
                    let fragment =
                        self.lay_member(member, around, room, is_row, Some(wanted.max(0)));
                    member.fragment = Some(fragment);
                }
            }
            let Some(fragment) = member.fragment.take() else {
                continue;
            };
            let own = if is_row {
                fragment.height
            } else {
                fragment.width
            };
            let spare = size - own - around_it;
            let place = cross
                + member.across.0
                + match (is_before, is_after) {
                    (true, true) => (spare / 2).max(0),
                    (true, false) => spare.max(0),
                    (false, true) => 0,
                    _ => match align {
                        Align::Center => spare / 2,
                        Align::End => spare,
                        Align::Baseline if is_row => {
                            let first = fragment
                                .baselines
                                .map_or(fragment.height, |(first, _)| first);
                            base - member.across.0 - first
                        }
                        _ => 0,
                    },
                };
            if style.margin[first].is_auto() {
                main += each;
            }
            let start = main + member.along.0;
            let (x, y) = if is_row {
                (start, place)
            } else {
                (place, start)
            };
            let shift = self.shift(id, (fragment.width, fragment.height), room);
            if content.baselines.is_none() {
                content.add_baselines(y, fragment.baselines);
            }
            main += member.main + member.margins() + gap + between;
            if style.margin[last].is_auto() {
                main += each;
            }
            content.put(x, y, shift, fragment);
        }
    }
}
