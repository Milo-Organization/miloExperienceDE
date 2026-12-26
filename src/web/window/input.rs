//! What the mouse and the keyboard do.

use super::popup::Popup;
use super::{draw, shelf, strip};
use crate::pages::address::Address;
use crate::pages::typed::MOST;
use crate::{Browser, LINE, Target};
use alloc::string::{String, ToString};
use alloc::vec;
use uno::screen::KeyEvent;
use uno::widgets::TextField;
use uno::windows::{CopiedText, Event};
use uno::{Error, keys};

impl Browser {
    pub fn react(&mut self, event: Event) -> Result<(), Error> {
        match event {
            Event::Resize { width, height } => {
                self.window.resize(width, height)?;
                self.is_dirty = true;
            }
            Event::Look(look) => self.is_dirty |= self.ui.follow(look),
            Event::Key(key) if !key.is_pressed => {
                (self.held, self.last_key) = (key.held, None);
                if self.asking.is_none() && self.popup.is_none() {
                    self.release_for_page(key);
                }
            }
            Event::Key(key) => {
                self.held = key.held;
                let is_repeated = self.last_key.replace(key.code) == Some(key.code);
                self.press(key, is_repeated)?;
                self.is_dirty = true;
            }
            Event::Wheel(_) if self.asking.is_some() => {}
            Event::Wheel(lines) => {
                self.close_popup();
                let window = self.room();
                let view = self.tabs[self.now].view.as_mut();
                if view.is_some_and(|view| view.scroll_list(window, lines)) {
                    self.is_dirty = true;
                } else {
                    let distance = lines.clamp(-100, 100) * LINE;
                    self.scroll_by(distance);
                    self.tell_wheel(distance);
                }
            }
            Event::Mouse { x, y, buttons } => self.point(x, y, buttons)?,
            Event::Copied { length, secret } => {
                let text = CopiedText::new(length, secret)?;
                let mut bytes = vec![0; text.len().min(4 * MOST)];
                let length = text.read(&mut bytes);
                if let Some(field) = self.popup.as_mut().and_then(Popup::field) {
                    let text = String::from_utf8_lossy(&bytes[..length]);
                    text.chars().for_each(|c| field.insert(c));
                    self.name_group();
                    self.is_dirty = true;
                } else if self.tabs[self.now].is_typing {
                    let text = String::from_utf8_lossy(&bytes[..length]);
                    self.replace_chosen();
                    text.trim()
                        .chars()
                        .for_each(|c| self.tabs[self.now].field.insert(c));
                    self.is_dirty = true;
                } else if let Some(view) = &mut self.tabs[self.now].view
                    && let Some(field) = view.typing()
                {
                    let text = String::from_utf8_lossy(&bytes[..length]).replace('\r', "");
                    text.chars().for_each(|c| field.insert(c));
                    if let Some(node) = view.focus {
                        self.tell_typed(node, &text);
                    }
                    self.is_dirty = true;
                }
            }
            Event::Focus(false) => {
                self.close_popup();
                self.hover.clear();
                self.is_dirty = true;
            }
            _ => {}
        }
        Ok(())
    }

    fn target_at(&self, x: i32, y: i32) -> Option<Target> {
        if let Some(popup) = &self.popup {
            return popup.target_at(x, y);
        }
        let shelf = shelf::target_at(&self.downloads, self.window.area(), x, y);
        if shelf.is_some() {
            return shelf;
        }
        if y < draw::TABS {
            let width = self.window.width();
            let now = self.tabs[self.now].id;
            let places = strip::places(&self.tabs, &self.groups, now, width);
            return strip::target_at(&places, width, x, y);
        }
        let window = self.room();
        let buttons = [Target::Back, Target::Forward, Target::Reload];
        let mut buttons = buttons.into_iter();
        if let Some(target) = buttons.find(|&target| draw::button_area(target).contains(x, y)) {
            return Some(target);
        }
        if draw::field_area(window).contains(x, y) {
            let tab = &self.tabs[self.now];
            let address = tab.view.as_ref().filter(|_| !tab.is_typing);
            let is_site = address.is_some_and(|view| {
                let area = draw::site_area(self.window.area(), &view.address);
                area.contains(x, y)
            });
            return Some(if is_site { Target::Site } else { Target::Field });
        }
        if !draw::page_area(window).contains(x, y) {
            return None;
        }
        let view = self.tabs[self.now].view.as_ref()?;
        if view.open.is_some() {
            return view.option_at(window, x, y).map(Target::Choice);
        }
        if draw::scroll_bar(window).contains(x, y) {
            return Some(Target::ScrollBar);
        }
        view.target_at(x, y - draw::TOP)
    }

    pub fn point(&mut self, x: i32, y: i32, buttons: u8) -> Result<(), Error> {
        let (pressed, released) = (buttons & !self.buttons, self.buttons & !buttons);
        (self.pointer, self.buttons) = ((x, y), buttons);
        if let Some(asking) = &mut self.asking {
            let window = self.window.area();
            let question = asking.about.question(&asking.title, &asking.text);
            let (changed, clicked) = asking.dialog.point(window, &question, (x, y), buttons);
            self.is_dirty |= changed;
            if let Some(button) = clicked {
                self.answer(button);
            }
            return Ok(());
        }
        let under = self.target_at(x, y);
        self.show_controls(under);
        let (changed, clicked) = self.hover.update(under, buttons);
        self.is_dirty |= changed;
        let window = self.room();
        let has_scripts = self.has_scripts();
        let mut is_page = false;
        if let Some(view) = &mut self.tabs[self.now].view {
            is_page = self.popup.is_none()
                && view.open.is_none()
                && under != Some(Target::ScrollBar)
                && draw::page_area(window).contains(x, y);
            let place = is_page.then_some((x, y - draw::TOP));
            self.is_dirty |= view.hover(place, buttons & 1 != 0);
            view.has_acted |= is_page && pressed != 0;
        }
        self.tell_mouse(pressed, released, is_page);
        if released & 1 != 0 {
            self.end_marking();
            self.release_sound();
        } else if buttons & 1 != 0 && pressed & 1 == 0 {
            self.go_on_marking();
            self.hold_sound();
        }
        if buttons & 1 == 0 {
            self.is_dirty |= self.drag.take().is_some();
        } else if pressed & 1 == 0 && self.drag.is_some() {
            self.drag_tab(x);
            return Ok(());
        }
        if let Some(popup) = self.popup.as_mut().filter(|_| pressed != 0)
            && under.is_none()
        {
            if popup.click(x, y) {
                self.is_dirty = true;
                return Ok(());
            }
            self.close_popup();
            // The same click does nothing else, but the menu can open again.
            if pressed & 2 == 0 {
                return Ok(());
            }
        }
        if pressed & 2 != 0 && self.popup.is_none() {
            self.open_popup(x, y, under);
            return Ok(());
        }
        if pressed & 1 != 0
            && self.popup.is_none()
            && let Some(Target::Tab(id)) = under
        {
            if let Some(place) = self.tab_place(id) {
                self.open_tab(place);
            }
            self.hold_tab(id, x);
            return Ok(());
        }
        if pressed & 1 != 0 && self.popup.is_none() {
            if under == Some(Target::Field) {
                if self.tabs[self.now].is_typing {
                    self.tabs[self.now].is_all_chosen = false;
                    self.tabs[self.now].field.click(draw::field_area(window), x);
                } else {
                    self.start_typing();
                }
            } else {
                self.tabs[self.now].is_typing = false;
            }
            if let Some(view) = &mut self.tabs[self.now].view {
                if !matches!(under, Some(Target::Choice(_))) {
                    view.open = None;
                }
                // Scripts decide themselves what gets the focus.
                if !has_scripts {
                    view.focus = match under {
                        Some(Target::Input(node)) => Some(node),
                        _ => None,
                    };
                    view.update_states();
                }
            }
            if is_page {
                self.start_marking(under);
                self.press_sound(under);
            }
            self.is_dirty = true;
        }
        if self.hover.held() == Some(Target::ScrollBar)
            && let Some(view) = &mut self.tabs[self.now].view
        {
            let track = draw::scroll_bar(window);
            let scroll = draw::scroll_of(view, window);
            let half = scroll.thumb(track).height / 2;
            view.goal = scroll.first_at(track, y.saturating_sub(half)) as i32;
            self.is_dirty |= view.scroll != view.goal;
            view.scroll = view.goal;
        }
        let link = |target| match target {
            Some(Target::Link(node)) => {
                let view = self.tabs[self.now].view.as_ref()?;
                Some((view.link(node)?, view.wants_tab(node)))
            }
            _ => None,
        };
        // The middle button opens links in tabs of their own, and closes tabs.
        if pressed & 4 != 0 {
            match under {
                Some(Target::Tab(id) | Target::CloseTab(id)) => self.close_tab(id),
                _ => {
                    if let Some((address, _)) = link(under) {
                        let from = self.page_address();
                        self.open_in_tab(address, from, false);
                    }
                }
            }
            return Ok(());
        }
        match clicked {
            Some(Target::Back) => self.go_back(),
            Some(Target::Forward) => self.go_forward(),
            Some(Target::Reload) => self.reload(),
            // The page itself gets the click, and says what should happen.
            Some(Target::Link(_) | Target::Input(_) | Target::Fold(_)) if has_scripts => {}
            Some(Target::Link(_)) => {
                if let Some((address, wants_tab)) = link(clicked) {
                    self.follow(address, wants_tab);
                }
            }
            Some(Target::Site) => self.open_site_popup(),
            Some(Target::Input(node)) => self.click_field(node),
            Some(Target::Choice(option)) => self.click_option(option),
            Some(Target::Fold(node)) => {
                if let Some(view) = &mut self.tabs[self.now].view {
                    view.fold(node);
                    self.is_dirty = true;
                }
            }
            Some(Target::Entry(place)) => self.click_entry(place)?,
            Some(Target::CloseTab(id)) => self.close_tab(id),
            Some(Target::Group(id)) => self.fold_group(id),
            Some(Target::NewTab) => self.new_tab(None),
            Some(Target::Color(color)) => self.color_group(color),
            Some(Target::Stop(place)) => self.stop_download(place),
            Some(Target::Folder(_)) => self.open_folder()?,
            _ => {}
        }
        Ok(())
    }

    /// Puts the address into the field, to be replaced or changed.
    fn start_typing(&mut self) {
        let address = self.tabs[self.now].address();
        let address = address.map_or(String::new(), Address::to_string);
        self.tabs[self.now].field = TextField::new(&address);
        self.tabs[self.now].is_typing = true;
        self.tabs[self.now].is_all_chosen = !address.is_empty();
    }

    fn replace_chosen(&mut self) {
        if core::mem::take(&mut self.tabs[self.now].is_all_chosen) {
            self.tabs[self.now].field = TextField::default();
        }
    }

    fn press(&mut self, key: KeyEvent, is_repeated: bool) -> Result<(), Error> {
        if let Some(asking) = &mut self.asking {
            let question = asking.about.question(&asking.title, &asking.text);
            if let Some(button) = asking.dialog.press(key, &question) {
                self.answer(button);
            }
            return Ok(());
        }
        if let Some(popup) = &mut self.popup {
            let field = popup.field().filter(|_| key.held & KeyEvent::CONTROL == 0);
            if let Some(field) = field
                && !matches!(key.code, keys::ESCAPE | keys::ENTER)
            {
                field.press(key);
                self.name_group();
                return Ok(());
            }
            if popup.field().is_some() && key.held & KeyEvent::CONTROL != 0 {
                if key.letter() == 'v' {
                    self.window.paste()?;
                }
                return Ok(());
            }
            self.close_popup();
            if matches!(key.code, keys::ESCAPE | keys::ENTER) {
                return Ok(());
            }
        }
        let has_control = key.held & KeyEvent::CONTROL != 0;
        let has_alt = key.held & KeyEvent::ALT != 0;
        let has_shift = key.held & KeyEvent::SHIFT != 0;
        match key.code {
            keys::LEFT if has_alt => self.go_back(),
            keys::RIGHT if has_alt => self.go_forward(),
            keys::F5 => self.reload(),
            keys::TAB if has_control => self.next_tab(has_shift),
            _ if has_control && !has_alt => match key.letter() {
                't' if has_shift => self.reopen_tab(),
                't' => self.new_tab(None),
                'w' => self.close_tab(self.tabs[self.now].id),
                // The last number is for the last tab, however many there are.
                '9' => self.open_tab(self.tabs.len() - 1),
                number @ '1'..='8' => {
                    let place = number as usize - '1' as usize;
                    if place < self.tabs.len() {
                        self.open_tab(place);
                    }
                }
                'l' => self.start_typing(),
                'r' => self.reload(),
                // It goes to the address, or to a field of the page.
                'v' => self.window.paste()?,
                'a' if self.tabs[self.now].is_typing => self.tabs[self.now].is_all_chosen = true,
                'c' if self.tabs[self.now].is_typing => {
                    let text: String = self.tabs[self.now].field.text().collect();
                    self.window.copy(&text)?;
                }
                _ if self.tabs[self.now].is_typing => {}
                _ => self.press_for_page(key, is_repeated),
            },
            _ if self.tabs[self.now].is_typing => self.press_in_field(key),
            _ => self.press_for_page(key, is_repeated),
        }
        Ok(())
    }

    fn press_in_field(&mut self, key: KeyEvent) {
        match key.code {
            keys::ESCAPE => self.tabs[self.now].is_typing = false,
            keys::ENTER if self.tabs[self.now].is_all_chosen => {
                // A long address does not fit into the field, so take the real one.
                let view = self.tabs[self.now].view.as_ref();
                if let Some(address) = view.map(|view| view.address.clone()) {
                    self.go_to(address, true);
                }
            }
            keys::ENTER => {
                let text: String = self.tabs[self.now].field.text().collect();
                self.go_to_text(&text);
            }
            keys::BACKSPACE | keys::DELETE if self.tabs[self.now].is_all_chosen => {
                self.replace_chosen()
            }
            _ => {
                if !key.character.is_control() {
                    self.replace_chosen();
                }
                self.tabs[self.now].is_all_chosen = false;
                self.tabs[self.now].field.press(key);
            }
        }
    }

    pub fn press_in_page(&mut self, key: KeyEvent) {
        let page = (self.page_height() - 60).max(LINE);
        match key.code {
            keys::UP => self.scroll_by(-2 * LINE),
            keys::DOWN => self.scroll_by(2 * LINE),
            keys::PAGE_UP => self.scroll_by(-page),
            keys::PAGE_DOWN => self.scroll_by(page),
            keys::HOME => self.scroll_by(i32::MIN / 2),
            keys::END => self.scroll_by(i32::MAX / 2),
            keys::ESCAPE => {
                self.stop_loading();
                if let Some(view) = &mut self.tabs[self.now].view
                    && view.marks.take().is_some()
                {
                    view.tell_marked();
                }
            }
            keys::BACKSPACE => self.go_back(),
            _ if key.character == ' ' => self.scroll_by(page),
            _ => {}
        }
    }
}
