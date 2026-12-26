//! Boxes in rows and columns that a page has chosen.

use super::boxes::{BoxId, Kind};
use super::tracks::{Lines, Need, sizes, starts};
use super::{Content, Flow, Loose, Space};
use crate::css::style::{Align, GridLine, GridStyle, Style, Track, TrackSize};
use crate::css::values::Length;
use alloc::vec::Vec;

struct Member {
    id: BoxId,
    /// The first row and column, and how many of them.
    row: (usize, usize),
    column: (usize, usize),
}

struct Placed {
    members: Vec<Member>,
    columns: Vec<Track>,
    rows: Vec<Track>,
}

const MOST_LINES: i32 = 1000;

/// Where something starts, if that is known, and over how many tracks it goes.
fn span(start: &GridLine, end: &GridLine, lines: &Lines) -> (Option<i32>, i32) {
    let count = lines.tracks.len() as i32;
    let place = |line: &GridLine| match line {
        GridLine::Number(number) if *number > 0 => Some(number - 1),
        GridLine::Number(number) => Some((count + 1 + number).max(0)),
        GridLine::Name(one, two, number) => {
            Some(lines.find((*one, *two), *number).unwrap_or(count))
        }
        _ => None,
    };
    let long = |line: &GridLine| match line {
        GridLine::Span(span) => (*span).clamp(1, MOST_LINES),
        _ => 1,
    };
    match (place(start), place(end)) {
        (Some(start), Some(end)) if end > start => (Some(start), end - start),
        (Some(start), Some(end)) if end < start => (Some(end), start - end),
        (Some(start), _) => (Some(start), long(end)),
        (None, Some(end)) => (Some((end - long(start)).max(0)), long(start)),
        (None, None) => (None, long(start).max(long(end))),
    }
}

/// Which places are taken, row after row.
struct Taken {
    columns: usize,
    cells: Vec<bool>,
}

impl Taken {
    fn is_free(&self, row: usize, column: usize, size: (usize, usize)) -> bool {
        column + size.1 <= self.columns
            && (row..row + size.0).all(|row| {
                let start = row * self.columns + column;
                (start..start + size.1).all(|cell| !self.cells.get(cell).is_some_and(|cell| *cell))
            })
    }

    fn take(&mut self, row: usize, column: usize, size: (usize, usize)) {
        let needed = (row + size.0) * self.columns;
        if self.cells.len() < needed {
            self.cells.resize(needed, false);
        }
        for row in row..row + size.0 {
            for column in column..(column + size.1).min(self.columns) {
                self.cells[row * self.columns + column] = true;
            }
        }
    }
}

impl Flow<'_> {
    fn gaps(&self, style: &Style, width: i32, height: Option<i32>) -> (i32, i32) {
        (
            style.gap.0.or_zero(width),
            style.gap.1.get(height).unwrap_or(0),
        )
    }

    /// Finds the row and column of everything in a grid.
    fn place(
        &self,
        style: &Style,
        children: &[BoxId],
        room: Option<i32>,
        height: Option<i32>,
    ) -> Placed {
        let nothing = GridStyle::default();
        let grid = style.grid.as_deref().unwrap_or(&nothing);
        let gaps = self.gaps(style, room.unwrap_or(0), height);
        let mut columns = Lines::new(&grid.columns, room, gaps.0);
        let mut rows = Lines::new(&grid.rows, height, gaps.1);
        let auto = Track {
            least: TrackSize::Length(Length::Auto),
            most: TrackSize::Length(Length::Auto),
        };
        let more = |tracks: &[Track], place: usize| {
            if tracks.is_empty() {
                auto.clone()
            } else {
                tracks[place % tracks.len()].clone()
            }
        };
        // Areas give names to the lines around them.
        let wide = grid.areas.iter().map(Vec::len).max().unwrap_or(0);
        let explicit = (columns.tracks.len(), rows.tracks.len());
        for place in columns.tracks.len()..wide {
            columns
                .tracks
                .push(more(&grid.auto_columns, place - explicit.0));
            columns.names.push(Vec::new());
        }
        for place in rows.tracks.len()..grid.areas.len() {
            rows.tracks.push(more(&grid.auto_rows, place - explicit.1));
            rows.names.push(Vec::new());
        }
        let area = |name| {
            let mut found: Option<[usize; 4]> = None;
            for (row, names) in grid.areas.iter().enumerate() {
                for (column, _) in names.iter().enumerate().filter(|(_, own)| **own == name) {
                    let [top, left, bottom, right] = found.unwrap_or([row, column, row, column]);
                    found = Some([
                        top.min(row),
                        left.min(column),
                        bottom.max(row),
                        right.max(column),
                    ]);
                }
            }
            found
        };
        let mut order: Vec<BoxId> = children.to_vec();
        order.retain(|&child| !self.style(child).is_loose());
        order.sort_by_key(|&child| self.style(child).order);
        // Those with a place of their own come first, then those with a row.
        let mut spans = Vec::new();
        let mut count = columns.tracks.len().max(1);
        for &child in &order {
            let [row_start, column_start, row_end, column_end] = &self.style(child).lines;
            let found = match (row_start, column_start) {
                (GridLine::Name(name, ..), GridLine::Name(other, ..)) if name == other => {
                    area(*name)
                }
                _ => None,
            };
            let (row, column) = match found {
                Some([top, left, bottom, right]) => (
                    (Some(top as i32), (bottom - top + 1) as i32),
                    (Some(left as i32), (right - left + 1) as i32),
                ),
                None => {
                    let mut row = span(row_start, row_end, &rows);
                    let mut column = span(column_start, column_end, &columns);
                    // A name can also stand for only one side of an area.
                    if let GridLine::Name(name, ..) = row_start
                        && let Some([top, _, bottom, _]) = area(*name)
                    {
                        row = (Some(top as i32), (bottom - top + 1) as i32);
                    }
                    if let GridLine::Name(name, ..) = column_start
                        && let Some([_, left, _, right]) = area(*name)
                    {
                        column = (Some(left as i32), (right - left + 1) as i32);
                    }
                    (row, column)
                }
            };
            let limit = |span: (Option<i32>, i32)| {
                (
                    span.0.map(|start| start.clamp(0, MOST_LINES) as usize),
                    span.1.clamp(1, MOST_LINES) as usize,
                )
            };
            let (row, column) = (limit(row), limit(column));
            count = count.max(column.0.unwrap_or(0) + column.1);
            spans.push((child, row, column));
        }
        // The other way round, everything just changes its role.
        let goes_down = grid.goes_down;
        if goes_down {
            count = rows.tracks.len().max(1);
            for (_, row, column) in &mut spans {
                core::mem::swap(row, column);
                count = count.max(column.0.unwrap_or(0) + column.1);
            }
        }
        let mut taken = Taken {
            columns: count,
            cells: Vec::new(),
        };
        let mut found: Vec<Option<(usize, usize)>> = spans.iter().map(|_| None).collect();
        for (place, (_, row, column)) in spans.iter().enumerate() {
            if let (Some(first), Some(start)) = (row.0, column.0) {
                taken.take(first, start, (row.1, column.1));
                found[place] = Some((first, start));
            }
        }
        for (place, (_, row, column)) in spans.iter().enumerate() {
            if let (Some(first), None) = (row.0, column.0) {
                let size = (row.1, column.1);
                let start = (0..count).find(|&start| taken.is_free(first, start, size));
                let start = start.unwrap_or(0);
                taken.take(first, start, size);
                found[place] = Some((first, start));
            }
        }
        let mut cursor = (0, 0);
        for (place, (_, row, column)) in spans.iter().enumerate() {
            if found[place].is_some() {
                continue;
            }
            if grid.is_dense {
                cursor = (0, 0);
            }
            let size = (row.1, column.1.min(count));
            if let Some(start) = column.0 {
                if start < cursor.1 {
                    cursor.0 += 1;
                }
                cursor.1 = start;
                while !taken.is_free(cursor.0, start, size) && start + size.1 <= count {
                    cursor.0 += 1;
                }
            } else {
                while !taken.is_free(cursor.0, cursor.1, size) {
                    cursor.1 += 1;
                    if cursor.1 + size.1 > count {
                        cursor = (cursor.0 + 1, 0);
                    }
                }
            }
            taken.take(cursor.0, cursor.1, size);
            found[place] = Some(cursor);
        }
        let mut members = Vec::new();
        for ((id, row, column), found) in spans.into_iter().zip(found) {
            let (first, start) = found.unwrap_or((0, 0));
            let (row, column) = ((first, row.1), (start, column.1.min(count.max(1))));
            let (row, column) = if goes_down {
                (column, row)
            } else {
                (row, column)
            };
            members.push(Member { id, row, column });
        }
        let last = |of: fn(&Member) -> (usize, usize)| {
            let ends = members.iter().map(|member| of(member).0 + of(member).1);
            ends.max().unwrap_or(0)
        };
        let (wide, high) = (last(|member| member.column), last(|member| member.row));
        for place in columns.tracks.len()..wide {
            columns
                .tracks
                .push(more(&grid.auto_columns, place - explicit.0));
        }
        for place in rows.tracks.len()..high {
            rows.tracks.push(more(&grid.auto_rows, place - explicit.1));
        }
        // Columns that are only there as often as they fit can go away.
        for (place, can_vanish) in columns.can_vanish.iter().enumerate() {
            let is_used = members.iter().any(|member| {
                (member.column.0..member.column.0 + member.column.1).contains(&place)
            });
            if *can_vanish && !is_used {
                let nothing = TrackSize::Length(crate::css::values::ZERO);
                columns.tracks[place] = Track {
                    least: nothing.clone(),
                    most: nothing,
                };
            }
        }
        while columns.can_vanish.last() == Some(&true) && columns.tracks.len() > wide {
            columns.tracks.pop();
            columns.can_vanish.pop();
        }
        Placed {
            members,
            columns: columns.tracks,
            rows: rows.tracks,
        }
    }

    fn column_needs(&mut self, members: &[Member]) -> Vec<Need> {
        let needs = members.iter().map(|member| {
            let (mut least, most) = self.range(member.id);
            if self.style(member.id).is_clipped() {
                least = 0;
            }
            Need {
                start: member.column.0,
                count: member.column.1,
                least,
                most,
            }
        });
        needs.collect()
    }

    pub(super) fn grid_range(&mut self, style: &Style, children: &[BoxId]) -> (i32, i32) {
        let placed = self.place(style, children, None, None);
        let gap = self.gaps(style, 0, None).0;
        let mut needs = self.column_needs(&placed.members);
        let gaps = gap * (placed.columns.len() as i32 - 1).max(0);
        let sum = |needs: &[Need]| {
            let sizes = sizes(&placed.columns, needs, None, gap, Align::Start);
            sizes.iter().sum::<i32>() + gaps
        };
        let most = sum(&needs);
        for need in &mut needs {
            need.most = need.least;
        }
        (sum(&needs).min(most), most)
    }

    pub(super) fn grid(
        &mut self,
        style: &Style,
        children: &[BoxId],
        width: i32,
        height: Option<i32>,
    ) -> Content {
        let mut content = Content::sided(style, width);
        for &child in children {
            if self.style(child).is_loose() {
                content.loose.push(Loose {
                    id: child,
                    x: content.from_right.unwrap_or(0),
                    y: 0,
                });
            }
        }
        let placed = self.place(style, children, Some(width), height);
        let gaps = self.gaps(style, width, height);
        let needs = self.column_needs(&placed.members);
        let widths = sizes(
            &placed.columns,
            &needs,
            Some(width),
            gaps.0,
            style.justify_content,
        );
        let lefts = starts(&widths, Some(width), gaps.0, style.justify_content);
        let whole = |starts: &[i32], sizes: &[i32], (start, count): (usize, usize)| {
            let last = (start + count - 1).min(sizes.len().saturating_sub(1));
            let start = start.min(last);
            starts[start]..starts[last] + sizes[last]
        };
        let mut needs = Vec::new();
        for member in &placed.members {
            let room = whole(&lefts, &widths, member.column).len() as i32;
            let space = self.cell_space(member.id, style, room, None);
            let fragment = self.layout(member.id, space);
            let margins = self.margins(member.id, room);
            let size = fragment.height + margins[0] + margins[2];
            needs.push(Need {
                start: member.row.0,
                count: member.row.1,
                least: size,
                most: size,
            });
        }
        let heights = sizes(&placed.rows, &needs, height, gaps.1, style.align_content);
        let heights = if height.is_none() {
            // Shares of an unknown height are as high as they need to be.
            sizes(&placed.rows, &needs, None, gaps.1, style.align_content)
        } else {
            heights
        };
        let tops = starts(&heights, height, gaps.1, style.align_content);
        for member in &placed.members {
            let id = member.id;
            let own = self.style(id);
            let across = whole(&lefts, &widths, member.column);
            let down = whole(&tops, &heights, member.row);
            let room = (across.len() as i32, down.len() as i32);
            let margins = self.margins(id, room.0);
            let align = match (own.align_self, style.align_items) {
                (Align::Normal, Align::Normal) => Align::Stretch,
                (Align::Normal, align) | (align, _) => align,
            };
            let mut space = self.cell_space(id, style, room.0, Some(room.1));
            let is_thing = matches!(self.boxes[id].kind, Kind::Thing(_));
            let has_auto = own.margin[0].is_auto() || own.margin[2].is_auto();
            if align == Align::Stretch && own.height.is_auto() && !is_thing && !has_auto {
                let (border, padding) = self.edges(id, room.0);
                let edges = border[0] + border[2] + padding[0] + padding[2];
                let wanted = (room.1 - margins[0] - margins[2]).max(0);
                space.force.1 = Some(self.limit_height(id, wanted, Some(room.1), edges));
            }
            let fragment = self.layout(id, space);
            let free = (
                room.0 - fragment.width - margins[1] - margins[3],
                room.1 - fragment.height - margins[0] - margins[2],
            );
            let (start, end) = self.sides(style);
            let x = place_in(
                self.justify_of(id, style),
                free.0,
                (own.margin[start].is_auto(), own.margin[end].is_auto()),
            );
            let y = place_in(
                align,
                free.1,
                (own.margin[0].is_auto(), own.margin[2].is_auto()),
            );
            let (x, y) = (
                across.start + margins[start] + x,
                down.start + margins[0] + y,
            );
            let shift = self.shift(
                id,
                (fragment.width, fragment.height),
                (room.0, Some(room.1)),
            );
            if content.baselines.is_none() {
                content.add_baselines(y, fragment.baselines);
            }
            content.put(x, y, shift, fragment);
        }
        content.height = heights.iter().sum::<i32>() + gaps.1 * (heights.len() as i32 - 1).max(0);
        content
    }

    fn justify_of(&self, id: BoxId, around: &Style) -> Align {
        match (self.style(id).justify_self, around.justify_items) {
            (Align::Normal, Align::Normal) => Align::Stretch,
            (Align::Normal, align) | (align, _) => align,
        }
    }

    fn cell_space(&self, id: BoxId, around: &Style, width: i32, height: Option<i32>) -> Space {
        let style = self.style(id);
        let has_auto = style.margin[1].is_auto() || style.margin[3].is_auto();
        if self.justify_of(id, around) == Align::Stretch && !has_auto {
            Space::new(width, height)
        } else {
            Space::fit(width, height)
        }
    }
}

fn place_in(align: Align, free: i32, autos: (bool, bool)) -> i32 {
    match (autos, align) {
        ((true, true), _) => (free / 2).max(0),
        ((true, false), _) => free.max(0),
        ((false, true), _) => 0,
        (_, Align::Center) => free / 2,
        (_, Align::End) => free,
        _ => 0,
    }
}
