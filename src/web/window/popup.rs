//! The menu that the right button of the mouse opens, and the one of a group.

use super::asking::About;
use super::draw;
use super::strip::{COLORS, Group};
use super::view::View;
use crate::pages::address::Address;
use crate::pages::cookies::{self, site::site};
use crate::pages::downloads::Source;
use crate::{Browser, Target};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::text::{self, Style};
use uno::widgets::{Hover, TextField, Touch, Ui};
use uno::{Error, Program};

const ROW: i32 = 36;
const EDGE: i32 = 6;
/// The room for the name of a group, and for its colors.
const NAME: i32 = 48;
const DOTS: i32 = 40;
/// How far apart the colors are.
const DOT: i32 = 30;
/// The longest that the names of groups can be.
const LONGEST: usize = 40;
/// The most to look for on the internet, and how much of it the menu shows.
const LONGEST_WORDS: usize = 300;
const SHORT: usize = 24;

#[derive(Clone)]
enum Action {
    /// Opens a link in a tab, or in a window of its own.
    Tab(Address),
    Window(Address),
    Copy(Address),
    Save(Address),
    /// Looks for words in a tab of its own.
    Search(String),
    /// These are about what is marked, or about the field with the cursor.
    CopyMarked,
    Cut,
    Paste,
    MarkAll,
    /// These are about tabs.
    New(Option<u32>),
    Repeat(u32),
    Close(u32),
    CloseOthers(u32),
    Reopen,
    /// Puts a tab into a new group, or into one that is there.
    Group(u32),
    Join(u32, u32),
    Leave(u32),
    /// Forgets what the site of the page keeps, or asks whether to forget all of them.
    Forget,
    ForgetAll,
    /// These are about groups.
    Ungroup(u32),
    CloseGroup(u32),
}

struct Entry {
    icon: Icon,
    text: String,
    action: Action,
}

fn entry(icon: Icon, text: &str, action: Action) -> Entry {
    Entry {
        icon,
        text: text.into(),
        action,
    }
}

pub struct Popup {
    area: Area,
    entries: Vec<Entry>,
    /// The group that it is about, and its name.
    group: Option<(u32, TextField)>,
}

impl Popup {
    fn new(
        entries: Vec<Entry>,
        group: Option<(u32, TextField)>,
        corner: (i32, i32),
        room: Area,
    ) -> Self {
        let widths = entries
            .iter()
            .map(|entry| text::width(Style::BODY, &entry.text));
        let mut width = widths.max().unwrap_or(0) + 66;
        let mut height = entries.len() as i32 * ROW + 2 * EDGE;
        if group.is_some() {
            width = width.max(COLORS as i32 * DOT + 2 * EDGE + 8);
            height += NAME + DOTS;
        }
        let width = width.min(room.width - 8);
        let area = Area::new(
            corner.0.min(room.width - width - 4).max(0),
            corner.1.min(room.height - height - 4).max(0),
            width,
            height,
        );
        Self {
            area,
            entries,
            group,
        }
    }

    /// What can be done with the things at a place on the page.
    fn for_page(view: &View, x: i32, y: i32) -> Vec<Entry> {
        let mut entries = Vec::new();
        let link = match view.target_at(x, y) {
            Some(Target::Link(node)) => view.link(node),
            _ => None,
        };
        if let Some(link) = link {
            entries.extend([
                entry(Icon::ADD, "Open in a new tab", Action::Tab(link.clone())),
                entry(
                    Icon::OPEN_IN_NEW,
                    "Open in a new window",
                    Action::Window(link.clone()),
                ),
                entry(Icon::COPY, "Copy the link", Action::Copy(link.clone())),
                entry(Icon::DOWNLOAD, "Save what it leads to", Action::Save(link)),
            ]);
        }
        if let Some(picture) = view.picture_at(x, y) {
            entries.push(entry(
                Icon::IMAGE,
                "Save the picture",
                Action::Save(picture),
            ));
        }
        if let Some((sound, is_film)) = view.sound_at(x, y) {
            let save = Action::Save(sound);
            entries.push(if is_film {
                entry(Icon::DOWNLOAD, "Save the video", save)
            } else {
                entry(Icon::MUSIC_NOTE, "Save the sound", save)
            });
        }
        if view.has_marks() {
            let marked = view.marked_text();
            let words: Vec<&str> = marked.split_whitespace().collect();
            let words = words.join(" ");
            entries.push(entry(Icon::COPY, "Copy", Action::CopyMarked));
            if (1..=LONGEST_WORDS).contains(&words.len()) {
                let short = &words[..words.floor_char_boundary(SHORT)];
                let dots = if short.len() < words.len() { "…" } else { "" };
                let text = format!("Search for \"{short}{dots}\"");
                entries.push(entry(Icon::SEARCH, &text, Action::Search(words)));
            }
        }
        if entries.is_empty() {
            let page = &view.address;
            let copy = Action::Copy(page.clone());
            entries.push(entry(Icon::COPY, "Copy the address", copy));
            // There is nothing to save if it did not open.
            if view.problem.is_none() {
                let save = Action::Save(page.clone());
                entries.push(entry(Icon::DOWNLOAD, "Save this page", save));
                entries.push(entry(Icon::CHECK, "Mark everything", Action::MarkAll));
            }
        }
        entries
    }

    /// Where the entries start.
    fn top(&self) -> i32 {
        let more = if self.group.is_some() { NAME + DOTS } else { 0 };
        self.area.y + EDGE + more
    }

    fn name_area(&self) -> Area {
        let area = self.area;
        Area::new(
            area.x + EDGE + 2,
            area.y + EDGE + 2,
            area.width - 2 * EDGE - 4,
            NAME - 8,
        )
    }

    fn color_area(&self, color: usize) -> Area {
        let x = self.area.x + EDGE + 4 + color as i32 * DOT;
        Area::new(x, self.area.y + EDGE + NAME, DOT, DOTS - 6)
    }

    pub fn target_at(&self, x: i32, y: i32) -> Option<Target> {
        if self.group.is_some() {
            let mut colors = 0..COLORS;
            let color = colors.find(|&color| self.color_area(color).contains(x, y));
            if let Some(color) = color {
                return Some(Target::Color(color));
            }
        }
        let row = (y - self.top()).div_euclid(ROW);
        let is_in = self.area.contains(x, y) && (0..self.entries.len() as i32).contains(&row);
        is_in.then_some(Target::Entry(row as usize))
    }

    /// Returns whether a click was in here.
    pub fn click(&mut self, x: i32, y: i32) -> bool {
        let name = self.name_area();
        if let Some((_, field)) = self.group.as_mut().filter(|_| name.contains(x, y)) {
            field.click(name, x);
        }
        self.area.contains(x, y)
    }

    /// The field for the name of the group.
    pub fn field(&mut self) -> Option<&mut TextField> {
        self.group.as_mut().map(|(_, field)| field)
    }

    pub fn draw(&self, canvas: &mut Canvas, ui: &Ui, groups: &[Group], hover: &Hover<Target>) {
        let scheme = &ui.scheme;
        canvas.round(self.area, 14, scheme.container_high, 256);
        canvas.round_line(self.area, 14, 1, scheme.outline, 120);
        if let Some((id, field)) = &self.group {
            let area = self.name_area();
            field.draw_in(canvas, ui, area, true);
            if field.text().next().is_none() {
                let hint = Area::new(area.x + 20, area.y, area.width - 30, area.height);
                let color = scheme.on_surface_quiet;
                canvas.write_left(hint, Style::BODY, "Name this group", color);
            }
            let group = groups.iter().find(|group| group.id == *id);
            for color in 0..COLORS {
                let area = self.color_area(color);
                let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
                let (back, front) = scheme.accent(color);
                let radius = if hover.touch(Target::Color(color)) == Touch::None {
                    10
                } else {
                    12
                };
                canvas.circle(x, y, radius, back, 256);
                if group.is_some_and(|group| group.color == color) {
                    canvas.icon(area, 16, Icon::CHECK, front);
                }
            }
        }
        for (place, entry) in self.entries.iter().enumerate() {
            let y = self.top() + place as i32 * ROW;
            let line = Area::new(self.area.x + EDGE, y, self.area.width - 2 * EDGE, ROW);
            if hover.touch(Target::Entry(place)) != Touch::None {
                canvas.round(line, 10, scheme.on_surface, 24);
            }
            let icon = Area::new(line.x + 10, y, 20, ROW);
            canvas.icon(icon, 20, entry.icon, scheme.on_surface_quiet);
            let room = Area::new(line.x + 42, y, line.width - 46, ROW);
            canvas.write_left(room, Style::BODY, &entry.text, scheme.on_surface);
        }
    }
}

impl Browser {
    pub fn open_popup(&mut self, x: i32, y: i32, under: Option<Target>) {
        let room = self.room();
        let entries = match under {
            Some(Target::Tab(id) | Target::CloseTab(id)) => self.tab_entries(id),
            Some(Target::Group(id)) => return self.open_group_popup(id, x),
            _ if y < draw::TABS => self.strip_entries(),
            Some(Target::Input(node)) if self.focus_text(node) => self.text_entries(),
            _ => match &self.tabs[self.now].view {
                Some(view) if draw::page_area(room).contains(x, y) => {
                    Popup::for_page(view, x, y - draw::TOP)
                }
                _ => return,
            },
        };
        self.popup = Some(Popup::new(entries, None, (x, y), room));
        self.is_dirty = true;
    }

    /// What can be done in a text field.
    fn text_entries(&mut self) -> Vec<Entry> {
        let mut entries = Vec::new();
        if self.has_marks_in_field() {
            entries.push(entry(Icon::BACKSPACE, "Cut", Action::Cut));
            entries.push(entry(Icon::COPY, "Copy", Action::CopyMarked));
        }
        entries.push(entry(Icon::CONTENT_PASTE, "Paste", Action::Paste));
        entries.push(entry(Icon::CHECK, "Mark everything", Action::MarkAll));
        entries
    }

    fn strip_entries(&self) -> Vec<Entry> {
        let mut entries = Vec::from([entry(Icon::ADD, "New tab", Action::New(None))]);
        if !self.closed.is_empty() {
            let text = "Reopen the closed tab";
            entries.push(entry(Icon::UNDO, text, Action::Reopen));
        }
        entries
    }

    fn tab_entries(&self, id: u32) -> Vec<Entry> {
        let mut entries = self.strip_entries();
        let place = self.tab_place(id);
        let group = place.and_then(|place| self.tabs[place].group);
        entries.push(entry(Icon::COPY, "Duplicate", Action::Repeat(id)));
        let text = "Add to a new group";
        entries.push(entry(Icon::FOLDER, text, Action::Group(id)));
        for other in self.groups.iter().filter(|other| group != Some(other.id)) {
            let count = self.tabs.iter();
            let count = count.filter(|tab| tab.group == Some(other.id)).count();
            let text = match (other.name.as_str(), count) {
                ("", 1) => "Add to the group with 1 tab".into(),
                ("", count) => format!("Add to the group with {count} tabs"),
                (name, _) => format!("Add to \"{name}\""),
            };
            entries.push(entry(Icon::FOLDER, &text, Action::Join(id, other.id)));
        }
        if group.is_some() {
            let text = "Take out of the group";
            entries.push(entry(Icon::LOG_OUT, text, Action::Leave(id)));
        }
        entries.push(entry(Icon::CLOSE, "Close", Action::Close(id)));
        if self.tabs.len() > 1 {
            let text = "Close all others";
            entries.push(entry(Icon::CLOSE, text, Action::CloseOthers(id)));
        }
        entries
    }

    /// The menu about the site of the page, below its lock.
    pub fn open_site_popup(&mut self) {
        let Some(page) = self.page_address() else {
            return;
        };
        let text = format!("Sign out of {} and forget it", site(&page.host));
        let entries = Vec::from([
            entry(Icon::DELETE, &text, Action::Forget),
            entry(Icon::DELETE, "Forget all sites", Action::ForgetAll),
        ]);
        let area = draw::field_area(self.window.area());
        let corner = (area.x, area.bottom() + 4);
        self.popup = Some(Popup::new(entries, None, corner, self.room()));
        self.hover.clear();
        self.is_dirty = true;
    }

    /// Forgets the cookies and everything else that a site keeps, or all of them. The
    /// page that is open starts again without them.
    pub fn forget(&mut self, host: Option<&str>) {
        cookies::forget(host);
        self.storage.borrow_mut().forget(host);
        self.stop_loading();
        self.reload();
        self.is_dirty = true;
    }

    /// The menu with the name and the color of a group.
    fn open_group_popup(&mut self, id: u32, x: i32) {
        let Some(group) = self.groups.iter().find(|group| group.id == id) else {
            return;
        };
        let field = TextField::new(&group.name);
        let entries = Vec::from([
            entry(Icon::ADD, "New tab in this group", Action::New(Some(id))),
            entry(Icon::LOG_OUT, "Ungroup", Action::Ungroup(id)),
            entry(Icon::CLOSE, "Close the group", Action::CloseGroup(id)),
        ]);
        let corner = (x, draw::TABS + 2);
        self.popup = Some(Popup::new(entries, Some((id, field)), corner, self.room()));
        self.hover.clear();
        self.is_dirty = true;
    }

    /// The group that the menu is about.
    fn menu_group(&mut self) -> Option<(&mut Group, String)> {
        let (id, field) = self.popup.as_ref()?.group.as_ref()?;
        let name = field.text().take(LONGEST).collect();
        let group = self.groups.iter_mut().find(|group| group.id == *id)?;
        Some((group, name))
    }

    /// Takes over what someone typed as the name of a group.
    pub fn name_group(&mut self) {
        if let Some((group, name)) = self.menu_group() {
            group.name = name;
        }
    }

    pub fn color_group(&mut self, color: usize) {
        if let Some((group, _)) = self.menu_group() {
            group.color = color;
        }
        self.is_dirty = true;
    }

    pub fn close_popup(&mut self) {
        if self.popup.take().is_some() {
            self.hover.clear();
            self.is_dirty = true;
        }
    }

    pub fn click_entry(&mut self, place: usize) -> Result<(), Error> {
        let x = self.popup.as_ref().map_or(0, |popup| popup.area.x);
        let popup = self.popup.take();
        self.hover.clear();
        self.is_dirty = true;
        let entry = popup.as_ref().and_then(|popup| popup.entries.get(place));
        let Some(entry) = entry else {
            return Ok(());
        };
        match entry.action.clone() {
            Action::Tab(address) => {
                let from = self.page_address();
                self.open_in_tab(address, from, false);
            }
            Action::Window(address) => {
                let program = Program::start("web", &address.to_string());
                self.programs.extend(program);
            }
            Action::Copy(address) => self.window.copy(&address.to_string())?,
            Action::CopyMarked => self.copy_marked(),
            Action::Cut => self.cut_marked(),
            Action::Paste => self.window.paste()?,
            Action::MarkAll => self.mark_all(),
            Action::Search(words) => {
                if let Some(address) = crate::search(&words) {
                    self.open_in_tab(address, None, true);
                }
            }
            Action::Save(address) => {
                if let Some(page) = self.page_address() {
                    self.save(Source::Address(address, page));
                }
            }
            Action::Forget => {
                if let Some(page) = self.page_address() {
                    self.forget(Some(&page.host));
                }
            }
            Action::ForgetAll => self.ask(About::Forgetting),
            Action::New(group) => self.new_tab(group),
            Action::Repeat(tab) => self.repeat_tab(tab),
            Action::Close(tab) => self.close_tab(tab),
            Action::CloseOthers(tab) => self.close_others(tab),
            Action::Reopen => self.reopen_tab(),
            Action::Group(tab) => {
                // Its name can be typed right away.
                if let Some(group) = self.new_group(tab) {
                    self.open_group_popup(group, x);
                }
            }
            Action::Join(tab, group) => self.join_group(tab, group),
            Action::Leave(tab) => self.leave_group(tab),
            Action::Ungroup(group) => self.end_group(group),
            Action::CloseGroup(group) => self.close_group(group),
        }
        Ok(())
    }
}
