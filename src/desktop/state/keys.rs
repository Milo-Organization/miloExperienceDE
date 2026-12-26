//! What the keyboard does.

use super::Desktop;
use crate::frames::window::Fit;
use crate::panels::panel::Kind;
use uno::keys;
use uno::screen::KeyEvent;
use uno::windows::Event;

/// The scan codes of the digits 1 to 9.
const F11: u16 = 0x57;
const DIGITS: core::ops::RangeInclusive<u16> = 0x02..=0x0A;

impl Desktop {
    pub fn press(&mut self, key: KeyEvent) {
        if key.code == keys::SPACE && key.held & KeyEvent::WINDOWS != 0 {
            // The kernel has gone to the next keyboard layout.
            if key.is_pressed {
                self.windows_key = self.windows_key.and(Some(false));
                self.read_status();
            }
            return;
        }
        if self.press_guarded(key) {
            return;
        }
        let holds = |held: u8| key.held & held != 0;
        if self.switcher.is_some() && !holds(KeyEvent::ALT) {
            self.end_switch(true);
        }
        if matches!(key.code, keys::LEFT_WINDOWS | keys::RIGHT_WINDOWS) {
            // The key alone acts when it is let go without another one.
            if key.is_pressed {
                self.windows_key.get_or_insert(true);
            } else if self.windows_key.take() == Some(true) {
                self.toggle_panel(Kind::Launcher, None);
            }
            return;
        }
        if key.is_pressed {
            if let Some(alone) = &mut self.windows_key {
                *alone = false;
                if key.letter() == 'l' {
                    return self.lock();
                }
                if self.press_with_windows(key.code) {
                    return;
                }
            }
            match key.code {
                keys::POWER => return self.press_power(),
                F11 => {
                    self.close_panel();
                    self.toggle_full(self.active_id());
                    return;
                }
                keys::TAB if holds(KeyEvent::ALT) => {
                    self.close_panel();
                    self.switch(holds(KeyEvent::SHIFT));
                    return;
                }
                keys::F4 if holds(KeyEvent::ALT) => {
                    self.close(self.active_id());
                    return;
                }
                keys::ESCAPE if holds(KeyEvent::SHIFT) && holds(KeyEvent::CONTROL) => {
                    self.close_panel();
                    self.start("monitor", "");
                    return;
                }
                _ if key.letter() == 't' && holds(KeyEvent::ALT) && holds(KeyEvent::CONTROL) => {
                    self.close_panel();
                    self.start("terminal", "");
                    return;
                }
                _ => {}
            }
            if self.switcher.is_some() {
                match key.code {
                    keys::ESCAPE => self.end_switch(false),
                    keys::LEFT => self.switch(true),
                    keys::RIGHT => self.switch(false),
                    keys::ENTER => self.end_switch(true),
                    _ => {}
                }
                return;
            }
            if self.open_kind().is_some() {
                if key.code == keys::ESCAPE {
                    self.close_panel();
                } else {
                    self.press_panel(key);
                }
                return;
            }
        }
        if let Some(window) = self.active() {
            window.tell(Event::Key(key));
        }
    }

    /// The first press of the power button asks, and the second one is the
    /// answer.
    fn press_power(&mut self) {
        if self.open_kind() == Some(Kind::Power) {
            self.turn_off();
        } else {
            self.open_panel(Kind::Power, None);
        }
    }

    /// Returns whether the desktop used the key.
    fn press_with_windows(&mut self, code: u16) -> bool {
        let id = self.active_id();
        let fit = self.active().map_or(Fit::Free, |window| window.fit);
        match code {
            keys::LEFT => self.set_fit(id, Fit::Left),
            keys::RIGHT => self.set_fit(id, Fit::Right),
            keys::UP => self.set_fit(id, Fit::Enlarged),
            keys::DOWN if fit != Fit::Free => self.set_fit(id, Fit::Free),
            keys::DOWN => self.hide(id),
            code if DIGITS.contains(&code) => {
                let place = usize::from(code - DIGITS.start());
                if let Some(&(app, _)) = self.layout.items.get(place) {
                    self.close_panel();
                    self.click_app(app);
                }
            }
            _ => return false,
        }
        true
    }
}
