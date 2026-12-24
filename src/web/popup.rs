//! The menu that the right button of the mouse opens.

use super::address::Address;
use super::downloads::Source;
use super::view::View;
use super::{Browser, Target};
use alloc::string::ToString;
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};
use uno::widgets::{Hover, Touch, Ui};
use uno::{Error, Program};

const ROW: i32 = 36;
const EDGE: i32 = 6;

#[derive(Clone, Copy)]
enum Action {
    /// Opens a link in a window of its own.
    Open,
    Copy,
    Save,
}

struct Entry {
    icon: Icon,
    text: &'static str,
    action: Action,
    address: Address,
}

pub struct Popup {
    area: Area,
    entries: Vec<Entry>,
}

impl Popup {
    /// What can be done with the things at a place on the page. `y` is on the
    /// page, and `corner` in the window.
    fn new(view: &View, (x, y): (i32, i32), corner: (i32, i32), room: Area) -> Self {
        let mut entries = Vec::new();
        let entry = |icon, text, action, address: &Address| Entry {
            icon,
            text,
            action,
            address: address.clone(),
        };
        let link = view.link_at(x, y).map(|link| &view.page.links[link]);
        if let Some(link) = link {
            entries.push(entry(
                Icon::OPEN_IN_NEW,
                "Open in a new window",
                Action::Open,
                link,
            ));
            entries.push(entry(Icon::COPY, "Copy the link", Action::Copy, link));
            entries.push(entry(
                Icon::DOWNLOAD,
                "Save what it leads to",
                Action::Save,
                link,
            ));
        }
        let picture = view.picture_at(x, y);
        if let Some(picture) = picture.map(|place| &view.page.pictures[place].address) {
            entries.push(entry(
                Icon::IMAGE,
                "Save the picture",
                Action::Save,
                picture,
            ));
        }
        if entries.is_empty() {
            let page = &view.address;
            entries.push(entry(Icon::COPY, "Copy the address", Action::Copy, page));
            // There is nothing to save if it did not open.
            if view.problem.is_none() {
                entries.push(entry(Icon::DOWNLOAD, "Save this page", Action::Save, page));
            }
        }
        let widths = entries
            .iter()
            .map(|entry| text::width(Style::BODY, entry.text));
        let width = widths.max().unwrap_or(0) + 66;
        let height = entries.len() as i32 * ROW + 2 * EDGE;
        let area = Area::new(
            corner.0.min(room.width - width - 4).max(0),
            corner.1.min(room.height - height - 4).max(0),
            width,
            height,
        );
        Self { area, entries }
    }

    pub fn entry_at(&self, x: i32, y: i32) -> Option<usize> {
        let row = (y - self.area.y - EDGE).div_euclid(ROW);
        let is_in = self.area.contains(x, y) && (0..self.entries.len() as i32).contains(&row);
        is_in.then_some(row as usize)
    }

    pub fn draw(&self, canvas: &mut Canvas, ui: &Ui, hover: &Hover<Target>) {
        let scheme = &ui.scheme;
        canvas.round(self.area, 14, scheme.container_high, 256);
        canvas.round_line(self.area, 14, 1, scheme.outline, 120);
        for (place, entry) in self.entries.iter().enumerate() {
            let y = self.area.y + EDGE + place as i32 * ROW;
            let line = Area::new(self.area.x + EDGE, y, self.area.width - 2 * EDGE, ROW);
            if hover.touch(Target::Entry(place)) != Touch::None {
                canvas.round(line, 10, scheme.on_surface, 24);
            }
            let icon = Area::new(line.x + 10, y, 20, ROW);
            canvas.icon(icon, 20, entry.icon, scheme.on_surface_quiet);
            let room = Area::new(line.x + 42, y, line.width - 46, ROW);
            canvas.write_left(room, Style::BODY, entry.text, scheme.on_surface);
        }
    }
}

impl Browser {
    pub fn open_popup(&mut self, x: i32, y: i32) {
        let room = self.room();
        let page = super::draw::page_area(room);
        self.popup = match &self.view {
            Some(view) if page.contains(x, y) => {
                let place = (x, y - page.y + view.scroll);
                Some(Popup::new(view, place, (x, y), room))
            }
            _ => None,
        };
        self.is_dirty = true;
    }

    pub fn close_popup(&mut self) {
        if self.popup.take().is_some() {
            self.hover.clear();
            self.is_dirty = true;
        }
    }

    pub fn click_entry(&mut self, place: usize) -> Result<(), Error> {
        let popup = self.popup.take();
        let entry = popup.and_then(|mut popup| {
            let is_there = place < popup.entries.len();
            is_there.then(|| popup.entries.swap_remove(place))
        });
        self.hover.clear();
        self.is_dirty = true;
        let Some(Entry {
            action, address, ..
        }) = entry
        else {
            return Ok(());
        };
        match action {
            Action::Open => {
                let program = Program::start("web", &address.to_string());
                self.programs.extend(program);
            }
            Action::Copy => self.window.copy(&address.to_string())?,
            Action::Save => self.save(Source::Address(address)),
        }
        Ok(())
    }
}
