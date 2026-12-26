//! Tables, whose columns are as wide as their content needs.

use super::boxes::{BoxId, Kind};
use super::{Content, Flow, Loose, Space};
use crate::css::style::Display;
use crate::css::values::Length;
use alloc::vec::Vec;

struct Cell {
    id: BoxId,
    row: usize,
    column: usize,
    /// Over how many rows and columns it goes.
    rows: usize,
    columns: usize,
}

struct Row {
    /// The box of the row, and that of its group.
    ids: (Option<BoxId>, Option<BoxId>),
}

#[derive(Default)]
struct Table {
    captions: Vec<BoxId>,
    rows: Vec<Row>,
    cells: Vec<Cell>,
    columns: usize,
    loose: Vec<BoxId>,
}

/// How wide a column can be, and what the page wants.
#[derive(Clone, Copy, Default)]
struct Column {
    least: i32,
    most: i32,
    fixed: Option<i32>,
    percent: f32,
}

const MOST_COLUMNS: usize = 1000;

impl Flow<'_> {
    fn read_table(&self, children: &[BoxId]) -> Table {
        let mut table = Table::default();
        // How many rows further down each column is taken.
        let mut taken: Vec<usize> = Vec::new();
        // The head comes first and the foot last, wherever they are written.
        let mut order: Vec<(i32, BoxId)> = Vec::new();
        for &child in children {
            let node = self.boxes[child].node;
            let is = |name: &str| node.is_some_and(|node| self.tree.is(node, name));
            let place = if is("thead") {
                0
            } else if is("tfoot") {
                2
            } else {
                1
            };
            order.push((place, child));
        }
        order.sort_by_key(|(place, _)| *place);
        for (_, child) in order {
            let style = self.style(child);
            if style.is_loose() {
                table.loose.push(child);
                continue;
            }
            match (&self.boxes[child].kind, style.display) {
                (_, Display::Caption) => table.captions.push(child),
                (Kind::Table(cells), Display::Row) => {
                    self.read_row(&mut table, &mut taken, cells, (Some(child), None));
                }
                (Kind::Table(rows), Display::Rows) => {
                    taken.clear();
                    for &row in rows {
                        match &self.boxes[row].kind {
                            Kind::Table(cells) if self.style(row).display == Display::Row => {
                                let ids = (Some(row), Some(child));
                                self.read_row(&mut table, &mut taken, cells, ids);
                            }
                            _ => self.read_row(&mut table, &mut taken, &[row], (None, Some(child))),
                        }
                    }
                    taken.clear();
                }
                _ => self.read_row(&mut table, &mut taken, &[child], (None, None)),
            }
        }
        // Cells cannot go further down than the table.
        let count = table.rows.len();
        for cell in &mut table.cells {
            cell.rows = cell.rows.min(count - cell.row);
        }
        table
    }

    fn read_row(
        &self,
        table: &mut Table,
        taken: &mut Vec<usize>,
        cells: &[BoxId],
        ids: (Option<BoxId>, Option<BoxId>),
    ) {
        let row = table.rows.len();
        table.rows.push(Row { ids });
        let mut column = 0;
        for &id in cells {
            if self.style(id).is_loose() {
                table.loose.push(id);
                continue;
            }
            while taken.get(column).is_some_and(|rows| *rows > 0) {
                column += 1;
            }
            let number = |name: &str| {
                let node = self.boxes[id].node?;
                let value = self.tree.element(node)?.get(name)?;
                value.trim_ascii().parse::<usize>().ok()
            };
            let columns = number("colspan").unwrap_or(1).clamp(1, MOST_COLUMNS);
            // Zero means all rows that are left.
            let rows = match number("rowspan") {
                Some(0) => usize::MAX / 2,
                rows => rows.unwrap_or(1).min(65_534),
            };
            if taken.len() < column + columns {
                taken.resize(column + columns, 0);
            }
            taken[column..column + columns].fill(rows);
            table.cells.push(Cell {
                id,
                row,
                column,
                rows,
                columns,
            });
            column += columns;
        }
        table.columns = table.columns.max(column);
        taken
            .iter_mut()
            .for_each(|rows| *rows = rows.saturating_sub(1));
    }

    fn spacing(&self, id: BoxId) -> (i32, i32) {
        let text = &self.style(id).text;
        if text.joins_borders {
            // Neighbors share their lines.
            return (-1, -1);
        }
        (text.border_spacing.0 as i32, text.border_spacing.1 as i32)
    }

    fn columns_of(&mut self, id: BoxId, table: &Table, room: Option<i32>) -> Vec<Column> {
        let mut columns = alloc::vec![Column::default(); table.columns];
        let is_fixed = self.style(id).is_fixed_table && room.is_some();
        let gap = self.spacing(id).0;
        let mut wide = Vec::new();
        for cell in &table.cells {
            if is_fixed && cell.row > 0 {
                continue;
            }
            let style = self.style(cell.id);
            let (least, most) = if is_fixed {
                (0, 0)
            } else {
                self.range(cell.id)
            };
            let mut fixed = None;
            let mut percent = 0.0;
            match &style.width {
                Length::Sum(_, share) if *share > 0.0 => percent = *share,
                length => {
                    if let Some(width) = length.get(None) {
                        let (border, padding) = self.edges(cell.id, 0);
                        let around = border[1] + border[3] + padding[1] + padding[3];
                        let more = if style.is_border_box { 0 } else { around };
                        fixed = Some((width + more).max(least));
                    }
                }
            }
            if cell.columns > 1 {
                wide.push((
                    cell.column,
                    cell.columns,
                    least,
                    fixed.map_or(most, |fixed| fixed.max(least)),
                    percent,
                ));
                continue;
            }
            let column = &mut columns[cell.column];
            column.least = column.least.max(least);
            column.most = column.most.max(fixed.unwrap_or(most));
            column.fixed = column.fixed.max(fixed);
            column.percent = column.percent.max(percent);
        }
        wide.sort_by_key(|(_, count, ..)| *count);
        for (start, count, least, most, percent) in wide {
            let own = &mut columns[start..start + count];
            let gaps = gap * (count as i32 - 1);
            let missing = percent - own.iter().map(|column| column.percent).sum::<f32>();
            if missing > 0.0 {
                let open = own.iter().filter(|column| column.percent == 0.0).count();
                for column in own.iter_mut().filter(|column| column.percent == 0.0) {
                    column.percent = missing / open as f32;
                }
            }
            let sum: i32 = own.iter().map(|column| column.least).sum();
            add_share(own, least - gaps - sum, |column| &mut column.least);
            let sum: i32 = own.iter().map(|column| column.most).sum();
            add_share(own, most - gaps - sum, |column| &mut column.most);
        }
        for column in &mut columns {
            column.most = column.most.max(column.least);
        }
        columns
    }

    pub(super) fn table_range(&mut self, id: BoxId, children: &[BoxId]) -> (i32, i32) {
        let table = self.read_table(children);
        let columns = self.columns_of(id, &table, None);
        let gap = self.spacing(id).0;
        let gaps = gap.max(0) * 2 + gap * (columns.len() as i32 - 1).max(0);
        let least: i32 = columns.iter().map(|column| column.least).sum();
        let mut most: i32 = columns.iter().map(|column| column.most).sum();
        // Shares of the table make it wide enough for what is in them.
        for column in columns.iter().filter(|column| column.percent > 0.0) {
            let whole = column.most as f32 * 100.0 / column.percent.min(100.0);
            most = most.max((whole as i32).min(100_000));
        }
        let captions = table.captions.iter().map(|&caption| self.range(caption).0);
        let caption = captions.max().unwrap_or(0);
        ((least + gaps).max(caption), (most + gaps).max(caption))
    }

    pub(super) fn table(
        &mut self,
        id: BoxId,
        children: &[BoxId],
        width: i32,
        height: Option<i32>,
    ) -> Content {
        let table = self.read_table(children);
        let mut content = Content::sided(self.style(id), width);
        for &loose in &table.loose {
            content.loose.push(Loose {
                id: loose,
                x: content.from_right.unwrap_or(0),
                y: 0,
            });
        }
        let mut y = 0;
        for &caption in &table.captions {
            let fragment = self.layout(caption, Space::new(width, None));
            let margins = self.margins(caption, width);
            let size = fragment.height;
            content.put(margins[3], y + margins[0], (0, 0), fragment);
            y += size + margins[0] + margins[2];
        }
        let gap = self.spacing(id);
        let (outer_x, outer_y) = (gap.0.max(0), gap.1.max(0));
        let columns = self.columns_of(id, &table, Some(width));
        let gaps = outer_x * 2 + gap.0 * (columns.len() as i32 - 1).max(0);
        let widths = share_width(&columns, width - gaps);
        let mut lefts = Vec::new();
        let mut x = outer_x;
        for width in &widths {
            lefts.push(x);
            x += width + gap.0;
        }
        let mut heights = alloc::vec![0; table.rows.len()];
        for (place, row) in table.rows.iter().enumerate() {
            let wanted = row.ids.0.and_then(|row| self.style(row).height.get(height));
            heights[place] = wanted.unwrap_or(0);
        }
        let mut order: Vec<&Cell> = table.cells.iter().collect();
        order.sort_by_key(|cell| cell.rows);
        let mut sizes = Vec::new();
        for cell in &order {
            let range = cell.column..cell.column + cell.columns;
            let width = widths[range].iter().sum::<i32>() + gap.0 * (cell.columns as i32 - 1);
            let space = Space::new(width, None).forced(Some(width), None);
            let size = self.layout(cell.id, space).height;
            sizes.push(width);
            let rows = &mut heights[cell.row..cell.row + cell.rows];
            let known = rows.iter().sum::<i32>() + gap.1 * (cell.rows as i32 - 1);
            if let Some(last) = rows.last_mut() {
                *last += (size - known).max(0);
            }
        }
        // Rows share what a table has more than it needs.
        let used =
            heights.iter().sum::<i32>() + gap.1 * (heights.len() as i32 - 1).max(0) + outer_y * 2;
        if let Some(height) = height {
            let free = height - y - used;
            let count = heights.len() as i32;
            if free > 0 && count > 0 {
                heights
                    .iter_mut()
                    .for_each(|height| *height += free / count);
            }
        }
        let mut tops = Vec::new();
        y += outer_y;
        for height in &heights {
            tops.push(y);
            y += height + gap.1;
        }
        self.put_rows(
            &table,
            &tops,
            &heights,
            x - gap.0 - outer_x,
            outer_x,
            &mut content,
        );
        for (cell, width) in order.iter().zip(sizes) {
            let rows = cell.row..cell.row + cell.rows;
            let height = heights[rows].iter().sum::<i32>() + gap.1 * (cell.rows as i32 - 1);
            let space = Space::new(width, None).forced(Some(width), Some(height));
            let fragment = self.layout(cell.id, space);
            let (x, y) = (lefts[cell.column], tops[cell.row]);
            if cell.row == 0 && content.baselines.is_none() {
                content.add_baselines(y, fragment.baselines);
            }
            content.put(x, y, (0, 0), fragment);
        }
        content.height = if heights.is_empty() {
            y
        } else {
            y - gap.1 + outer_y
        };
        content
    }

    /// What is behind rows and groups of rows. The cells are not in them, but above.
    fn put_rows(
        &self,
        table: &Table,
        tops: &[i32],
        heights: &[i32],
        width: i32,
        x: i32,
        to: &mut Content,
    ) {
        let mut groups: Vec<(BoxId, usize, usize)> = Vec::new();
        for (place, row) in table.rows.iter().enumerate() {
            if let Some(group) = row.ids.1 {
                match groups.last_mut() {
                    Some((id, _, last)) if *id == group => *last = place,
                    _ => groups.push((group, place, place)),
                }
            }
        }
        let rows = table.rows.iter().enumerate();
        let rows = rows.filter_map(|(place, row)| Some((row.ids.0?, place, place)));
        for (id, first, last) in groups.into_iter().chain(rows.collect::<Vec<_>>()) {
            let fragment = super::Fragment {
                of: id,
                width,
                height: tops[last] + heights[last] - tops[first],
                ..Default::default()
            };
            to.put(x, tops[first], (0, 0), alloc::rc::Rc::new(fragment));
        }
    }
}

/// Makes columns wider, those with more in them by more.
fn add_share(columns: &mut [Column], missing: i32, of: fn(&mut Column) -> &mut i32) {
    if missing <= 0 || columns.is_empty() {
        return;
    }
    let has_open = columns.iter().any(|column| column.fixed.is_none());
    let weight = |column: &Column| {
        if has_open && column.fixed.is_some() {
            0
        } else {
            i64::from(column.most.max(1))
        }
    };
    let total: i64 = columns.iter().map(weight).sum();
    let mut left = missing;
    let last = columns.iter().rposition(|column| weight(column) > 0);
    for (place, column) in columns.iter_mut().enumerate() {
        let part = (i64::from(missing) * weight(column) / total.max(1)) as i32;
        let part = if Some(place) == last { left } else { part };
        *of(column) += part;
        left -= part;
    }
}

/// Splits the width of a table into columns.
fn share_width(columns: &[Column], room: i32) -> Vec<i32> {
    let mut widths: Vec<i32> = columns.iter().map(|column| column.least).collect();
    let mut wanted = widths.clone();
    for (column, wanted) in columns.iter().zip(&mut wanted) {
        *wanted = if column.percent > 0.0 {
            ((room as f32 * column.percent / 100.0) as i32).max(column.least)
        } else {
            column.fixed.unwrap_or(column.most).max(column.least)
        };
    }
    // Shares come first, then sizes, and the rest is for everything else.
    let is_percent = |column: &Column| column.percent > 0.0;
    let is_fixed = |column: &Column| column.percent == 0.0 && column.fixed.is_some();
    let is_open = |column: &Column| column.percent == 0.0 && column.fixed.is_none();
    let groups: [&dyn Fn(&Column) -> bool; 3] = [&is_percent, &is_fixed, &is_open];
    for group in groups {
        let free = room - widths.iter().sum::<i32>();
        let places: Vec<usize> = (0..columns.len())
            .filter(|&place| group(&columns[place]))
            .collect();
        let missing: i64 = places
            .iter()
            .map(|&place| i64::from(wanted[place] - widths[place]))
            .sum();
        if free <= 0 || missing == 0 {
            continue;
        }
        let part = missing.min(i64::from(free));
        let mut left = part;
        for (order, &place) in places.iter().enumerate() {
            let own = i64::from(wanted[place] - widths[place]) * part / missing;
            let own = if order + 1 == places.len() { left } else { own };
            widths[place] += own as i32;
            left -= own;
        }
    }
    let free = room - widths.iter().sum::<i32>();
    if free > 0 && !columns.is_empty() {
        let group = groups
            .into_iter()
            .rev()
            .find(|group| columns.iter().any(group));
        let places: Vec<usize> = (0..columns.len())
            .filter(|&place| group.is_none_or(|group| group(&columns[place])))
            .collect();
        let total: i64 = places
            .iter()
            .map(|&place| i64::from(widths[place].max(1)))
            .sum();
        let mut left = free;
        for (order, &place) in places.iter().enumerate() {
            let own = (i64::from(widths[place].max(1)) * i64::from(free) / total) as i32;
            let own = if order + 1 == places.len() { left } else { own };
            widths[place] += own;
            left -= own;
        }
    }
    widths
}
