//! What the mouse and the keyboard do.

use super::view::View;
use super::{Browser, LINE, Target, draw, shelf};
use alloc::string::{String, ToString};
use alloc::vec;
use uno::screen::KeyEvent;
use uno::widgets::TextField;
use uno::windows::{CopiedText, Event};
use uno::{Error, Program, keys};

impl Browser {
    pub fn react(&mut self, event: Event) -> Result<(), Error> {
        match event {
            Event::Resize { width, height } => {
                self.window.resize(width, height)?;
                self.is_dirty = true;
            }
            Event::Look(look) => self.is_dirty |= self.ui.follow(look),
            Event::Key(key) if key.is_pressed => {
                self.press(key)?;
                self.is_dirty = true;
            }
            Event::Wheel(_) if self.asking.is_some() => {}
            Event::Wheel(lines) => {
                self.close_popup();
                let window = self.room();
                let view = self.view.as_mut();
                if view.is_some_and(|view| view.scroll_list(window, lines)) {
                    self.is_dirty = true;
                } else {
                    self.scroll_by(lines.clamp(-100, 100) * LINE);
                }
            }
            Event::Mouse { x, y, buttons } => self.point(x, y, buttons)?,
            Event::Copied { length, secret } => {
                let text = CopiedText::new(length, secret)?;
                let mut bytes = vec![0; text.len().min(4 * TextField::MOST)];
                let length = text.read(&mut bytes);
                if self.is_typing {
                    let text = String::from_utf8_lossy(&bytes[..length]);
                    self.replace_chosen();
                    text.trim().chars().for_each(|c| self.field.insert(c));
                    self.is_dirty = true;
                } else if let Some(field) = self.view.as_mut().and_then(View::typing) {
                    let text = String::from_utf8_lossy(&bytes[..length]);
                    text.chars().for_each(|c| field.insert(c));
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
            return popup.entry_at(x, y).map(Target::Entry);
        }
        let shelf = shelf::target_at(&self.downloads, self.window.area(), x, y);
        if shelf.is_some() {
            return shelf;
        }
        let window = self.room();
        let buttons = [Target::Back, Target::Forward, Target::Reload];
        let mut buttons = buttons.into_iter();
        if let Some(target) = buttons.find(|&target| draw::button_area(target).contains(x, y)) {
            return Some(target);
        }
        if draw::field_area(window).contains(x, y) {
            return Some(Target::Field);
        }
        if !draw::page_area(window).contains(x, y) {
            return None;
        }
        let view = self.view.as_ref()?;
        if view.open.is_some() {
            return view.option_at(window, x, y).map(Target::Choice);
        }
        if draw::scroll_bar(window).contains(x, y) {
            return Some(Target::ScrollBar);
        }
        let y = y - draw::BAR + view.scroll;
        let link = view.link_at(x, y).map(Target::Link);
        link.or_else(|| view.field_at(x, y).map(Target::Input))
    }

    pub fn point(&mut self, x: i32, y: i32, buttons: u8) -> Result<(), Error> {
        let pressed = buttons & !self.buttons;
        (self.pointer, self.buttons) = ((x, y), buttons);
        if let Some(dialog) = &mut self.asking {
            let window = self.window.area();
            let (changed, clicked) = dialog.point(window, &shelf::CLOSING, (x, y), buttons);
            self.is_dirty |= changed;
            if let Some(button) = clicked {
                self.answer(button);
            }
            return Ok(());
        }
        let under = self.target_at(x, y);
        let (changed, clicked) = self.hover.update(under, buttons);
        self.is_dirty |= changed;
        let window = self.room();
        if self.popup.is_some() && !matches!(under, Some(Target::Entry(_))) && pressed != 0 {
            self.close_popup();
            // The same click does nothing else, but the menu can open again.
            if pressed & 2 == 0 {
                return Ok(());
            }
        }
        if pressed & 2 != 0 && self.popup.is_none() {
            self.open_popup(x, y);
            return Ok(());
        }
        if pressed & 1 != 0 && self.popup.is_none() {
            if under == Some(Target::Field) {
                if self.is_typing {
                    self.is_all_chosen = false;
                    self.field.click(draw::field_area(window), x);
                } else {
                    self.start_typing();
                }
            } else {
                self.is_typing = false;
            }
            if let Some(view) = &mut self.view {
                if !matches!(under, Some(Target::Choice(_))) {
                    view.open = None;
                }
                view.focus = match under {
                    Some(Target::Input(place)) => Some(place),
                    _ => None,
                };
                if let Some(place) = view.focus
                    && let Some(area) = view.field_area(place)
                    && let Some(text) = view.typing()
                {
                    text.click(area, x);
                }
            }
            self.is_dirty = true;
        }
        if self.hover.held() == Some(Target::ScrollBar)
            && let Some(view) = &mut self.view
        {
            let track = draw::scroll_bar(window);
            let scroll = draw::scroll_of(view, window);
            let half = scroll.thumb(track).height / 2;
            view.goal = scroll.first_at(track, y.saturating_sub(half)) as i32;
            self.is_dirty |= view.scroll != view.goal;
            view.scroll = view.goal;
        }
        let link = |target| match target {
            Some(Target::Link(link)) => Some(self.view.as_ref()?.page.links[link].clone()),
            _ => None,
        };
        // The middle button opens links in a window of their own.
        if pressed & 4 != 0
            && let Some(address) = link(under)
        {
            if let Ok(program) = Program::start("web", &address.to_string()) {
                self.programs.push(program);
            }
            return Ok(());
        }
        match clicked {
            Some(Target::Back) => self.go_back(),
            Some(Target::Forward) => self.go_forward(),
            Some(Target::Reload) => self.reload(),
            Some(Target::Link(_)) => {
                if let Some(address) = link(clicked) {
                    self.go_to(address, false);
                }
            }
            Some(Target::Input(place)) => self.click_field(place),
            Some(Target::Choice(option)) => self.click_option(option),
            Some(Target::Entry(place)) => self.click_entry(place)?,
            Some(Target::Stop(place)) => self.stop_download(place),
            Some(Target::Folder(_)) => self.open_folder()?,
            _ => {}
        }
        Ok(())
    }

    /// Puts the address into the field, to be replaced or changed.
    fn start_typing(&mut self) {
        let address = match (&self.loading, &self.view) {
            (Some(loading), _) => loading.address.to_string(),
            (None, Some(view)) => view.address.to_string(),
            (None, None) => String::new(),
        };
        self.field = TextField::new(&address);
        self.is_typing = true;
        self.is_all_chosen = !address.is_empty();
    }

    fn replace_chosen(&mut self) {
        if core::mem::take(&mut self.is_all_chosen) {
            self.field = TextField::default();
        }
    }

    fn press(&mut self, key: KeyEvent) -> Result<(), Error> {
        if let Some(dialog) = &mut self.asking {
            if let Some(button) = dialog.press(key, &shelf::CLOSING) {
                self.answer(button);
            }
            return Ok(());
        }
        if self.popup.is_some() {
            self.close_popup();
            if key.code == keys::ESCAPE {
                return Ok(());
            }
        }
        let has_control = key.held & KeyEvent::CONTROL != 0;
        let has_alt = key.held & KeyEvent::ALT != 0;
        match key.code {
            keys::LEFT if has_alt => self.go_back(),
            keys::RIGHT if has_alt => self.go_forward(),
            keys::F5 => self.reload(),
            _ if has_control && !has_alt => match key.letter() {
                'l' => self.start_typing(),
                'r' => self.reload(),
                // It goes to the address, or to a field of the page.
                'v' => self.window.paste()?,
                'a' if self.is_typing => self.is_all_chosen = true,
                'c' if self.is_typing => {
                    let text: String = self.field.text().collect();
                    self.window.copy(&text)?;
                }
                _ => {}
            },
            _ if self.is_typing => self.press_in_field(key),
            _ => {
                if !self.press_in_form(key) {
                    self.press_in_page(key);
                }
            }
        }
        Ok(())
    }

    fn press_in_field(&mut self, key: KeyEvent) {
        match key.code {
            keys::ESCAPE => self.is_typing = false,
            keys::ENTER if self.is_all_chosen => {
                // A long address does not fit into the field, so take the real one.
                let view = self.view.as_ref();
                if let Some(address) = view.map(|view| view.address.clone()) {
                    self.go_to(address, true);
                }
            }
            keys::ENTER => {
                let text: String = self.field.text().collect();
                self.go_to_text(&text);
            }
            keys::BACKSPACE | keys::DELETE if self.is_all_chosen => self.replace_chosen(),
            _ => {
                if !key.character.is_control() {
                    self.replace_chosen();
                }
                self.is_all_chosen = false;
                self.field.press(key);
            }
        }
    }

    fn press_in_page(&mut self, key: KeyEvent) {
        let page = (self.page_height() - 60).max(LINE);
        match key.code {
            keys::UP => self.scroll_by(-2 * LINE),
            keys::DOWN => self.scroll_by(2 * LINE),
            keys::PAGE_UP => self.scroll_by(-page),
            keys::PAGE_DOWN => self.scroll_by(page),
            keys::HOME => self.scroll_by(i32::MIN / 2),
            keys::END => self.scroll_by(i32::MAX / 2),
            keys::ESCAPE => self.stop_loading(),
            keys::BACKSPACE => self.go_back(),
            _ if key.character == ' ' => self.scroll_by(page),
            _ => {}
        }
    }
}
