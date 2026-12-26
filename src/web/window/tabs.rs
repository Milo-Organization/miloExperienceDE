//! Opening, closing, moving and grouping tabs.

use super::strip::{self, COLORS, Group};
use super::tab::{Tab, Taken};
use crate::pages::address::Address;
use crate::pages::downloads::Source;
use crate::{Browser, Target};
use alloc::string::String;
use alloc::vec::Vec;

/// How many closed tabs can come back.
const CLOSED: usize = 20;
/// Only the tabs that were used last keep their pictures in memory.
const WITH_PICTURES: usize = 4;
/// How far the mouse has to go until it moves a tab.
const LEAST: i32 = 8;

/// A tab that the mouse holds.
pub struct Drag {
    id: u32,
    start: i32,
    is_moving: bool,
}

impl Browser {
    pub fn tab_place(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn put_tab(&mut self, place: usize, tab: Tab) {
        self.tabs.insert(place, tab);
        if place <= self.now && self.tabs.len() > 1 {
            self.now += 1;
        }
        self.is_dirty = true;
    }

    /// Opens an empty tab at the end, or at the end of a group.
    pub fn new_tab(&mut self, group: Option<u32>) {
        let last = self.tabs.iter().rposition(|tab| tab.group == group);
        let place = match (group, last) {
            (Some(_), Some(last)) => last + 1,
            _ => self.tabs.len(),
        };
        let id = self.new_id();
        self.put_tab(place, Tab::new(id, group));
        self.unfold(group);
        self.open_tab(place);
    }

    /// Opens an address next to the tab that is open. `from` is the page with the link,
    /// and `is_seen` goes there.
    pub fn open_in_tab(&mut self, address: Address, from: Option<Address>, is_seen: bool) {
        let (opener, group) = (self.tabs[self.now].id, self.tabs[self.now].group);
        // After those that came from the same page before.
        let next = self.tabs[self.now + 1..].iter();
        let count = next.take_while(|tab| tab.opener == Some(opener)).count();
        let place = self.now + 1 + count;
        let id = self.new_id();
        let mut tab = Tab::new(id, group);
        tab.opener = Some(opener);
        tab.is_typing = false;
        tab.load(address, None, from, false, &mut self.rest);
        self.put_tab(place, tab);
        if is_seen {
            self.open_tab(place);
        }
    }

    /// Shows another tab.
    pub fn open_tab(&mut self, place: usize) {
        self.now = place.min(self.tabs.len() - 1);
        self.tabs[self.now].used = uno::uptime();
        self.unfold(self.tabs[self.now].group);
        // Those that nobody looked at for a while need less memory.
        let mut order: Vec<usize> = (0..self.tabs.len()).filter(|&p| p != self.now).collect();
        order.sort_by_key(|&place| core::cmp::Reverse(self.tabs[place].used));
        for place in order.into_iter().skip(WITH_PICTURES - 1) {
            if let Some(view) = &mut self.tabs[place].view {
                self.rest.pictures.extend(view.drop_pictures());
            }
        }
        self.show_title();
    }

    /// Goes on to a tab that is not hidden.
    pub fn next_tab(&mut self, is_back: bool) {
        let count = self.tabs.len();
        let step = if is_back { count - 1 } else { 1 };
        let places = (1..count).map(|by| (self.now + by * step) % count);
        if let Some(place) = places.into_iter().find(|&place| !self.is_hidden(place)) {
            self.open_tab(place);
        }
    }

    fn is_hidden(&self, place: usize) -> bool {
        let group = self.tabs[place].group;
        let mut groups = self.groups.iter();
        groups.any(|one| group == Some(one.id) && one.is_folded)
    }

    /// The closest tab that `is_wanted`, first to the right.
    fn near(&self, place: usize, is_wanted: impl Fn(&Self, usize) -> bool) -> Option<usize> {
        let mut right = place + 1..self.tabs.len();
        let found = right.find(|&place| is_wanted(self, place));
        found.or_else(|| (0..place).rev().find(|&place| is_wanted(self, place)))
    }

    pub fn close_tab(&mut self, id: u32) {
        let Some(place) = self.tab_place(id) else {
            return;
        };
        if self.tabs.len() == 1 {
            // Without a tab there is nothing left.
            self.is_done |= self.may_close();
            return;
        }
        if place == self.now {
            let next = self.near(place, |browser, place| !browser.is_hidden(place));
            let next = next.or_else(|| self.near(place, |_, _| true));
            self.open_tab(next.unwrap_or(0));
        }
        let mut tab = self.tabs.remove(place);
        if place < self.now {
            self.now -= 1;
        }
        tab.close(&mut self.rest);
        self.closed.push((place, tab));
        if self.closed.len() > CLOSED {
            self.closed.remove(0);
        }
        self.drop_empty_groups();
        self.show_title();
    }

    pub fn close_others(&mut self, id: u32) {
        let others = self.tabs.iter().map(|tab| tab.id).filter(|&one| one != id);
        for other in others.collect::<Vec<_>>() {
            self.close_tab(other);
        }
    }

    pub fn close_group(&mut self, group: u32) {
        if self.tabs.iter().all(|tab| tab.group == Some(group)) {
            self.new_tab(None);
        }
        let own = self.tabs.iter().filter(|tab| tab.group == Some(group));
        for id in own.map(|tab| tab.id).collect::<Vec<_>>() {
            self.close_tab(id);
        }
    }

    /// Brings back the tab that was closed last.
    pub fn reopen_tab(&mut self) {
        let Some((place, mut tab)) = self.closed.pop() else {
            return;
        };
        let is_there = |group: &u32| self.groups.iter().any(|one| one.id == *group);
        tab.group = tab.group.filter(is_there);
        let address: String = tab.field.text().collect();
        if tab.view.is_none()
            && let Some(address) = Address::parse(&address)
        {
            tab.load(address, None, None, false, &mut self.rest);
        }
        tab.refresh(&mut self.rest);
        let place = place.min(self.tabs.len());
        let id = tab.id;
        self.put_tab(place, tab);
        self.regroup(place);
        if let Some(place) = self.tab_place(id) {
            self.open_tab(place);
        }
    }

    /// Another tab with the same page.
    pub fn repeat_tab(&mut self, id: u32) {
        let Some(place) = self.tab_place(id) else {
            return;
        };
        let address = self.tabs[place].address().cloned();
        self.open_tab(place);
        match address {
            Some(address) => self.open_in_tab(address, None, true),
            None => self.new_tab(self.tabs[place].group),
        }
    }

    // Groups.

    fn unfold(&mut self, group: Option<u32>) {
        let mut groups = self.groups.iter_mut();
        if let Some(group) = groups.find(|one| group == Some(one.id)) {
            group.is_folded = false;
        }
    }

    pub fn fold_group(&mut self, id: u32) {
        let Some(place) = self.groups.iter().position(|group| group.id == id) else {
            return;
        };
        self.is_dirty = true;
        if self.groups[place].is_folded {
            self.groups[place].is_folded = false;
            return;
        }
        if self.tabs[self.now].group == Some(id) {
            // The page that is open must not be hidden.
            let next = self.near(self.now, |browser, place| {
                browser.tabs[place].group != Some(id) && !browser.is_hidden(place)
            });
            match next {
                Some(next) => self.open_tab(next),
                None => self.new_tab(None),
            }
        }
        self.groups[place].is_folded = true;
    }

    /// Makes a group with one tab. Returns its number.
    pub fn new_group(&mut self, tab: u32) -> Option<u32> {
        let place = self.tab_place(tab)?;
        let id = self.new_id();
        // A color that few others have.
        let uses = |color: &usize| {
            let groups = self.groups.iter();
            groups.filter(|group| group.color == *color).count()
        };
        let color = (0..COLORS).min_by_key(uses)?;
        self.leave_group(tab);
        let place = self.tab_place(tab).unwrap_or(place);
        self.groups.push(Group {
            id,
            name: String::new(),
            color,
            is_folded: false,
        });
        self.tabs[place].group = Some(id);
        self.is_dirty = true;
        Some(id)
    }

    pub fn join_group(&mut self, tab: u32, group: u32) {
        let last = self.tabs.iter().rposition(|tab| tab.group == Some(group));
        let (Some(from), Some(last)) = (self.tab_place(tab), last) else {
            return;
        };
        self.tabs[from].group = Some(group);
        self.move_tab(from, if from < last { last } else { last + 1 });
        self.unfold(Some(group));
        self.drop_empty_groups();
    }

    /// Takes a tab out of its group, and puts it behind that.
    pub fn leave_group(&mut self, tab: u32) {
        let Some(from) = self.tab_place(tab) else {
            return;
        };
        let Some(group) = self.tabs[from].group.take() else {
            return;
        };
        let last = self.tabs.iter().rposition(|tab| tab.group == Some(group));
        if let Some(last) = last.filter(|&last| last > from) {
            self.move_tab(from, last);
        }
        self.drop_empty_groups();
    }

    /// The tabs stay, without the group.
    pub fn end_group(&mut self, group: u32) {
        for tab in &mut self.tabs {
            tab.group = tab.group.filter(|&one| one != group);
        }
        self.drop_empty_groups();
    }

    fn drop_empty_groups(&mut self) {
        let tabs = &self.tabs;
        let is_used = |group: &Group| tabs.iter().any(|tab| tab.group == Some(group.id));
        self.groups.retain(is_used);
        self.is_dirty = true;
    }

    /// Moves a tab, and keeps the same one open.
    fn move_tab(&mut self, from: usize, to: usize) {
        let open = self.tabs[self.now].id;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to.min(self.tabs.len()), tab);
        self.now = self.tab_place(open).unwrap_or(0);
        self.is_dirty = true;
    }

    /// A tab between two of the same group belongs to it. One that is not next to
    /// its own group any more has left it.
    fn regroup(&mut self, place: usize) {
        let before = place.checked_sub(1).map(|place| self.tabs[place].group);
        let after = self.tabs.get(place + 1).map(|tab| tab.group);
        let own = self.tabs[place].group;
        let group = match (before.flatten(), after.flatten()) {
            (Some(before), Some(after)) if before == after => Some(before),
            (before, after) if own == before || own == after => own,
            _ => None,
        };
        self.tabs[place].group = group;
        self.drop_empty_groups();
    }

    // The mouse.

    pub fn hold_tab(&mut self, id: u32, x: i32) {
        self.drag = Some(Drag {
            id,
            start: x,
            is_moving: false,
        });
    }

    /// Moves the tab that the mouse holds to where it is.
    pub fn drag_tab(&mut self, x: i32) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.is_moving |= x.abs_diff(drag.start) as i32 > LEAST;
        if !drag.is_moving {
            return;
        }
        let id = drag.id;
        let width = self.window.width();
        let places = strip::places(&self.tabs, &self.groups, self.tabs[self.now].id, width);
        let under = places.iter().find_map(|place| match place.target {
            Target::Tab(other) if (place.area.x..place.area.right()).contains(&x) => Some(other),
            _ => None,
        });
        let to = under.filter(|&other| other != id);
        if let Some(to) = to.and_then(|to| self.tab_place(to))
            && let Some(from) = self.tab_place(id)
        {
            self.move_tab(from, to);
            self.regroup(to);
        }
    }

    // Loading.

    /// Takes what is there now for every tab.
    pub fn take_pages(&mut self) {
        let room = self.page_room();
        let mut place = 0;
        while place < self.tabs.len() {
            let tab = &mut self.tabs[place];
            self.is_dirty |= tab.loading.is_some();
            match tab.take_page(room, &mut self.rest) {
                Taken::Nothing => {}
                Taken::Page => {
                    self.start_scripts(place);
                    if place == self.now {
                        self.show_title();
                    }
                }
                Taken::File(answer) => {
                    let id = tab.id;
                    let is_empty = tab.view.is_none() && tab.opener.is_some();
                    self.save(Source::Answer(answer));
                    // A tab that was only for this file is not needed.
                    if is_empty && self.tabs.len() > 1 {
                        self.close_tab(id);
                        self.closed.pop();
                        continue;
                    }
                }
            }
            place += 1;
        }
    }
}
