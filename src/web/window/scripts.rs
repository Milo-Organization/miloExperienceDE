//! Gives the scripts of pages their time, and does what they want from the browser.

use super::view::View;
use crate::pages::form::Kind;
use crate::pages::tree::Id;
use crate::script::page::Wish;
use crate::script::runner::{Given, Scripts, Task};
use crate::{Browser, LOAD};
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uno::Error;

/// How long scripts run before the window gets another look, in milliseconds.
const TIME: u64 = 14;
/// The same for tabs that nobody sees, and how often those get some.
const HIDDEN_TIME: u64 = 5;
const HIDDEN_REST: u64 = 250;

impl View {
    pub fn tell(&mut self, task: Task) {
        if let Some(scripts) = &mut self.scripts {
            scripts.tell(task);
        }
    }

    /// Does the page want to know about one of these events?
    pub fn hears(&self, kinds: &[&str]) -> bool {
        let Some((scripts, document)) = self.scripts.as_ref().zip(self.document.as_ref()) else {
            return false;
        };
        kinds.iter().any(|kind| scripts.hears(&document.tree, kind))
    }

    /// The page is at another place in its history now.
    pub fn tell_moved(&mut self, before: String) {
        let given = Vec::from([Given::Number(self.state as i32), Given::Text(before)]);
        self.tell(Task::Event("moved", None, given));
    }
}

impl Browser {
    /// Starts the scripts of a page that just opened.
    pub fn start_scripts(&mut self, place: usize) {
        if let Some(view) = &mut self.tabs[place].view {
            let scripts = Scripts::new(&mut self.library, view, self.storage.clone());
            view.scripts = scripts.map(Box::new);
        }
    }

    /// Goes on with the scripts of all tabs for a moment.
    pub fn run_scripts(&mut self) -> Result<(), Error> {
        let ids: Vec<u32> = self.tabs.iter().map(|tab| tab.id).collect();
        for id in ids {
            let Some(place) = self.tab_place(id) else {
                continue;
            };
            let is_seen = place == self.now;
            let tab = &mut self.tabs[place];
            let others = tab.back.len() + tab.forward.len();
            let Some(view) = &mut tab.view else {
                continue;
            };
            let Some(mut scripts) = view.scripts.take() else {
                continue;
            };
            view.outside = others;
            scripts.set_seen(is_seen);
            let now = uno::uptime();
            if is_seen || scripts.is_loading() || now >= scripts.worked + HIDDEN_REST {
                let scroll = view.scroll;
                let time = if is_seen { TIME } else { HIDDEN_TIME };
                scripts.work(view, now + time);
                scripts.worked = uno::uptime();
                let is_dirty = core::mem::take(&mut view.is_dirty) || view.scroll != scroll;
                self.is_dirty |= is_seen && is_dirty;
            }
            self.is_dirty |= is_seen && view.wants_look();
            let wishes = scripts.wishes();
            view.scripts = Some(scripts);
            for wish in wishes {
                self.grant(id, wish)?;
            }
        }
        self.ask_for_page();
        if self.tabs[self.now].title() != self.title {
            self.write_title();
        }
        Ok(())
    }

    /// How long no script has something to do.
    pub fn script_rest(&self) -> u64 {
        let rests = self.tabs.iter().enumerate().filter_map(|(place, tab)| {
            let view = tab.view.as_ref()?;
            let scripts = view.scripts.as_ref()?;
            let mut rest = scripts.rest();
            if place != self.now && !scripts.is_loading() {
                rest = rest.max(HIDDEN_REST);
            } else if view.is_old() {
                rest = rest.min(LOAD);
            }
            Some(rest)
        });
        rests.min().unwrap_or(u64::MAX)
    }

    /// Does what a page wants, if it may.
    fn grant(&mut self, id: u32, wish: Wish) -> Result<(), Error> {
        let Some(place) = self.tab_place(id) else {
            return Ok(());
        };
        let is_seen = place == self.now;
        let height = self.page_height();
        let tab = &mut self.tabs[place];
        let Some(view) = &mut tab.view else {
            return Ok(());
        };
        match wish {
            Wish::Go { address, replaces } => {
                // A page that goes on by itself right away is no place to return to.
                let scripts = view.scripts.as_ref();
                let is_passing = scripts.is_some_and(|scripts| scripts.is_passing());
                let is_typing = tab.is_typing;
                let from = Some(view.address.clone());
                tab.go_to(address, from, false, height, &mut self.rest);
                tab.is_typing = is_typing;
                if replaces || is_passing {
                    match (&mut tab.loading, &mut tab.view) {
                        (Some(loading), _) => loading.is_instead = true,
                        (None, Some(view)) => drop(view.before.pop()),
                        _ => {}
                    }
                }
                self.is_dirty = true;
            }
            Wish::Open(address) => {
                let from = Some(view.address.clone());
                self.open_in_tab(address, from, is_seen);
            }
            Wish::Reload => {
                let address = view.address.clone();
                tab.load(address, None, None, true, &mut self.rest);
                self.is_dirty = true;
            }
            Wish::Move(steps) => {
                let is_inside = view.go_along(steps);
                if !is_inside && steps < 0 {
                    tab.go_back(&mut self.rest);
                } else if !is_inside {
                    tab.go_forward(&mut self.rest);
                }
                self.is_dirty = true;
            }
            Wish::Send(form, button) => {
                view.notice();
                let forms = view.document.iter().flat_map(|document| &document.forms);
                let number = forms.map(|form| form.node).position(|node| node == form);
                if let Some(number) = number {
                    self.send_form(place, number, button);
                }
            }
            Wish::Ask(text, has_choice) => tab.question = Some((text, has_choice)),
            Wish::Copy(text) => self.window.copy(&text)?,
            // Everything else is about what someone just did.
            _ if !is_seen => {}
            Wish::Key(number) => {
                let key = self.keys.iter().find(|(known, _)| *known == number);
                if let Some(&(_, key)) = key {
                    self.press_usual(key);
                    self.is_dirty = true;
                }
            }
            Wish::Press(node) => {
                self.press_field(node);
                self.is_dirty = true;
            }
            Wish::Stay => self.undo_marking(),
            Wish::Click(node) => self.click_usual(node),
        }
        Ok(())
    }

    /// What a click on a link or a list does if no script has another idea.
    fn click_usual(&mut self, node: Id) {
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        view.notice();
        if let Some(address) = view.link(node) {
            let wants_tab = view.wants_tab(node);
            self.follow(address, wants_tab);
        } else if matches!(
            view.field(node).map(|field| &field.kind),
            Some(Kind::Choice(_))
        ) {
            self.click_field(node);
        }
    }

    /// Tells the page that someone typed in a field.
    pub fn tell_typed(&mut self, node: Id, text: &str) {
        if let Some(view) = &mut self.tabs[self.now].view {
            let given = Vec::from([Given::Text(text.to_string())]);
            view.tell(Task::Event("typed", Some(node), given));
        }
    }
}
