//! What someone does with forms: clicks, keys, lists of choices and sending.

use super::draw::{self, TOP};
use super::view::View;
use crate::pages::form::{self, Field, Input, Kind};
use crate::pages::tree::Id;
use crate::{Browser, Target};
use alloc::string::ToString;
use uno::drawing::{Area, Canvas};
use uno::keys;
use uno::screen::KeyEvent;
use uno::text::Style;
use uno::widgets::{Hover, Touch, Ui};

/// The height of an entry in a list of choices.
const ROW: i32 = 34;
const EDGE: i32 = 8;

/// A list that is open.
#[derive(Clone, Copy)]
pub struct Open {
    /// The element of the field.
    pub field: Id,
    /// The first option that is seen.
    pub first: usize,
}

impl View {
    /// What is known about a field of the page.
    pub fn field(&self, node: Id) -> Option<&Field> {
        self.document.as_ref()?.field(node)
    }

    fn option_count(&self, field: Id) -> usize {
        match self.field(field).map(|field| &field.kind) {
            Some(Kind::Choice(options)) => options.len(),
            _ => 0,
        }
    }

    /// The open list in the window, and how many options fit into it.
    pub fn list_area(&self, window: Area) -> Option<(Area, usize)> {
        let open = self.open?;
        let field = self.field_area(open.field)?.0.moved(0, TOP - self.scroll);
        let page = draw::page_area(window);
        let most = ((page.height - 4 * EDGE) / ROW).clamp(1, 12) as usize;
        let count = self.option_count(open.field).min(most);
        let height = count as i32 * ROW + 2 * EDGE;
        let y = (field.bottom() + 4).min(page.bottom() - height - EDGE);
        Some((
            Area::new(field.x, y.max(page.y), field.width.max(160), height),
            count,
        ))
    }

    pub fn option_at(&self, window: Area, x: i32, y: i32) -> Option<usize> {
        let (area, count) = self.list_area(window)?;
        let row = (y - area.y - EDGE).div_euclid(ROW);
        let is_in = area.contains(x, y) && (0..count as i32).contains(&row);
        is_in.then(|| self.open.map_or(0, |open| open.first) + row as usize)
    }

    /// Moves an open list. Returns whether there is one.
    pub fn scroll_list(&mut self, window: Area, lines: i32) -> bool {
        let Some((_, count)) = self.list_area(window) else {
            return false;
        };
        if let Some(mut open) = self.open {
            let last = self.option_count(open.field) - count;
            open.first = open.first.saturating_add_signed(lines as isize).min(last);
            self.open = Some(open);
        }
        true
    }

    /// The open list, above everything else on the page.
    pub fn draw_list(&self, canvas: &mut Canvas, ui: &Ui, hover: &Hover<Target>) {
        let (Some((area, count)), Some(open)) = (self.list_area(canvas.area()), self.open) else {
            return;
        };
        let Some(field) = self.field(open.field) else {
            return;
        };
        let Kind::Choice(options) = &field.kind else {
            return;
        };
        let chosen = match *self.inputs.get(field) {
            Input::Chosen(chosen) => chosen,
            _ => field.chosen,
        };
        let scheme = &ui.scheme;
        canvas.round(area, 14, scheme.container_high, 256);
        canvas.round_line(area, 14, 1, scheme.outline, 120);
        let shown = options.iter().enumerate().skip(open.first).take(count);
        for (row, (place, (text, _))) in shown.enumerate() {
            let y = area.y + EDGE + row as i32 * ROW;
            let line = Area::new(area.x + 6, y, area.width - 12, ROW);
            let is_chosen = chosen == place;
            let mut color = scheme.on_surface;
            if is_chosen {
                canvas.round(line, 10, scheme.secondary_container, 256);
                color = scheme.on_secondary_container;
            } else if hover.touch(Target::Choice(place)) != Touch::None {
                canvas.round(line, 10, scheme.on_surface, 24);
            }
            let room = Area::new(line.x + 9, y, line.width - 14, ROW);
            canvas.write_left(room, Style::BODY, text, color);
        }
    }
}

impl Browser {
    /// Someone clicked a field of the page.
    pub fn click_field(&mut self, node: Id) {
        let window = self.room();
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let Some(document) = &view.document else {
            return;
        };
        let Some(field) = document.field(node) else {
            return;
        };
        self.is_dirty = true;
        let input = view.inputs.get(field).into_owned();
        match (&field.kind, input) {
            (Kind::Button, _) => self.send(Some(node), node),
            (Kind::Reset, _) => {
                let fields = document.fields.iter();
                for other in fields.filter(|other| other.form == field.form) {
                    view.inputs.0.remove(&other.node);
                }
                view.update_states();
            }
            (kind, Input::On(is_on)) => {
                let is_on = !is_on || *kind == Kind::Radio;
                form::turn(&document.fields, &mut view.inputs, field, is_on);
                view.update_states();
            }
            (_, Input::Chosen(chosen)) => {
                view.open = Some(Open {
                    field: node,
                    first: 0,
                });
                // The chosen one is in the list right away.
                let count = view.list_area(window).map_or(1, |(_, count)| count);
                view.scroll_list(window, (chosen + 1).saturating_sub(count) as i32);
            }
            _ => {}
        }
    }

    pub fn click_option(&mut self, option: usize) {
        if let Some(view) = &mut self.tabs[self.now].view {
            let open = view.open.take();
            if let Some(open) = open {
                view.inputs.set(open.field, Input::Chosen(option));
            }
            self.hover.clear();
            self.is_dirty = true;
            if let Some(open) = open {
                self.tell_chosen(open.field);
            }
        }
    }

    /// Keys while a text field of the page has the focus, or a list is open.
    /// Returns whether the key was for that.
    pub fn press_in_form(&mut self, key: KeyEvent) -> bool {
        let height = draw::page_area(self.room()).height;
        let Some(view) = &mut self.tabs[self.now].view else {
            return false;
        };
        if key.code == keys::TAB {
            view.open = None;
            view.focus_next(key.held & KeyEvent::SHIFT != 0, height);
            view.update_states();
            return true;
        }
        if view.open.is_some() && key.code == keys::ESCAPE {
            view.open = None;
            return true;
        }
        let focus = view.focus;
        let Some(typed) = view.typing() else {
            return false;
        };
        match key.code {
            keys::ESCAPE => {
                view.focus = None;
                view.update_states();
            }
            keys::ENTER if !typed.has_lines => {
                if let Some(node) = focus {
                    self.send(None, node);
                }
            }
            keys::PAGE_UP | keys::PAGE_DOWN => return false,
            keys::UP | keys::DOWN if !typed.has_lines => return false,
            _ => typed.press(key),
        }
        true
    }

    /// Sends the form that a field is in.
    fn send(&mut self, button: Option<Id>, node: Id) {
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let Some(document) = &view.document else {
            return;
        };
        // Without a form, only the scripts of the page would know what to do.
        if let Some(number) = document.field(node).and_then(|field| field.form) {
            view.focus = None;
            self.send_form(self.now, number, button);
        }
    }

    /// Sends one of the forms of the page in a tab.
    pub fn send_form(&mut self, place: usize, number: usize, button: Option<Id>) {
        let Some(view) = &mut self.tabs[place].view else {
            return;
        };
        let Some(document) = &view.document else {
            return;
        };
        let fields = &document.fields;
        // Enter does what the first button of the form is for.
        let mut buttons = fields
            .iter()
            .filter(|field| field.form == Some(number) && field.kind == Kind::Button);
        let button = button.or_else(|| Some(buttons.next()?.node));
        let answer = form::written(&form::answers(fields, &view.inputs, number, button));
        let form = &document.forms[number];
        let address = form.address.clone();
        let is_unsafe = view.address.is_secure && !address.is_secure;
        let is_post = form.is_post;
        let from = Some(view.address.clone());
        let tab = &mut self.tabs[place];
        if is_unsafe {
            let problem = "this form would send what you typed without a secure connection, \
                           so it was stopped";
            tab.fail(address, problem.to_string(), &mut self.rest);
            self.show_title();
        } else if is_post {
            tab.load(address, Some(answer), from, false, &mut self.rest);
        } else {
            let address = form::with_question(&address, &answer);
            tab.load(address, None, from, false, &mut self.rest);
        }
    }
}
