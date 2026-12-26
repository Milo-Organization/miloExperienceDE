//! Marking text with the mouse, on a page and in its fields, and copying it.

use super::draw;
use super::marks::{Spot, Step};
use crate::pages::form::Kind;
use crate::pages::tree::Id;
use crate::script::runner::{Given, Task};
use crate::{Browser, Target};
use alloc::string::String;
use alloc::vec::Vec;
use uno::keys;
use uno::screen::KeyEvent;

/// Clicks that come this close after each other, in milliseconds and pixels, count
/// together.
const TOGETHER: u64 = 500;
const NEAR: u32 = 4;
/// The furthest that a page moves at once while someone marks what is not in the window.
const FASTEST: i32 = 48;

/// What the mouse marks while its button is down.
#[derive(Clone, Copy, PartialEq)]
enum Hold {
    /// The part of the page where it started.
    Page(Spot, Spot),
    Field(Id),
}

/// What is known about the last click.
pub struct Marking {
    time: u64,
    place: (i32, i32),
    step: Step,
    /// The shift key was down.
    goes_on: bool,
    hold: Option<Hold>,
    /// What was marked before it.
    before: Option<(Spot, Spot)>,
}

impl Default for Marking {
    fn default() -> Self {
        Self {
            time: 0,
            place: (0, 0),
            step: Step::Block,
            goes_on: false,
            hold: None,
            before: None,
        }
    }
}

fn is_near(one: (i32, i32), two: (i32, i32)) -> bool {
    one.0.abs_diff(two.0) <= NEAR && one.1.abs_diff(two.1) <= NEAR
}

impl Browser {
    /// The button of the mouse went down on the page.
    pub fn start_marking(&mut self, under: Option<Target>) {
        let (now, place) = (uno::uptime(), self.pointer);
        let marking = &mut self.marking;
        let is_again = now - marking.time < TOGETHER && is_near(place, marking.place);
        marking.step = match marking.step {
            Step::Letter if is_again => Step::Word,
            Step::Word if is_again => Step::Block,
            _ => Step::Letter,
        };
        (marking.time, marking.place, marking.hold) = (now, place, None);
        marking.goes_on = self.held & KeyEvent::SHIFT != 0;
        let has_scripts = self.has_scripts();
        let marking = &mut self.marking;
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        marking.before = view.marks;
        let (x, y) = (place.0, place.1 - draw::TOP);
        match under {
            // Scripts say themselves whether the field gets this.
            Some(Target::Input(node)) if !has_scripts => {
                view.marks = None;
                self.press_field(node);
            }
            Some(_) => view.marks = None,
            None => {
                let old = view.marks.take();
                let tree = view.document.as_ref().map(|document| &document.tree);
                let mut around = view.around(x, y).into_iter();
                let element = around.find(|&id| tree.is_some_and(|t| t.element(id).is_some()));
                let style = element.and_then(|id| view.styles.get(id));
                if style.is_some_and(|style| !style.text.can_mark) {
                    return;
                }
                let Some(spot) = view.spot_at(x, y) else {
                    return;
                };
                let (start, end) = match old {
                    Some((from, _)) if marking.goes_on => (from, from),
                    _ => view.unit_at(spot, marking.step),
                };
                marking.hold = Some(Hold::Page(start, end));
                view.marks = Some((start, end));
                self.go_on_marking();
            }
        }
    }

    /// Puts the cursor into a text field where the mouse went down last.
    pub fn press_field(&mut self, node: Id) {
        let marking = &mut self.marking;
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let place = (marking.place.0, marking.place.1 - draw::TOP + view.scroll);
        view.click_text(node, place, marking.step, marking.goes_on);
        if view.typing().is_some() && self.buttons & 1 != 0 {
            marking.hold = Some(Hold::Field(node));
            self.go_on_marking();
        }
    }

    /// The mouse moved with its button down.
    pub fn go_on_marking(&mut self) {
        let Some(hold) = self.marking.hold else {
            return;
        };
        let pointer = self.pointer;
        let is_there = is_near(pointer, self.marking.place) && !self.marking.goes_on;
        let step = self.marking.step;
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let (x, y) = (pointer.0, pointer.1 - draw::TOP);
        match hold {
            Hold::Field(node) => {
                if !is_near(pointer, self.marking.place) && view.focus == Some(node) {
                    view.click_text(node, (x, y + view.scroll), Step::Letter, true);
                }
            }
            Hold::Page(start, end) => {
                let Some(spot) = view.spot_at(x, y).filter(|_| !is_there) else {
                    return;
                };
                let (from, to) = view.unit_at(spot, step);
                view.marks = Some(if from < start {
                    (end, from)
                } else {
                    (start, to.max(end))
                });
            }
        }
        self.is_dirty = true;
    }

    /// The button of the mouse went up again.
    pub fn end_marking(&mut self) {
        self.marking.hold = None;
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        if !view.has_marks() {
            view.marks = None;
        }
        if view.marks != self.marking.before {
            self.marking.before = view.marks;
            view.tell_marked();
        }
    }

    /// The page did not want that press of the button to do something.
    pub fn undo_marking(&mut self) {
        self.marking.hold = None;
        if let Some(view) = &mut self.tabs[self.now].view {
            view.marks = self.marking.before;
            self.is_dirty = true;
        }
    }

    /// Moves the page while someone marks more than what is in the window.
    pub fn pull(&mut self) {
        if !matches!(self.marking.hold, Some(Hold::Page(..))) {
            return;
        }
        let area = draw::page_area(self.room());
        let y = self.pointer.1;
        let away = (y - area.y).min(0) + (y - area.bottom() + 1).max(0);
        if away != 0 {
            self.scroll_by(away.clamp(-FASTEST, FASTEST));
        }
    }

    /// What is marked, in the field with the cursor or on the page.
    pub fn marked_text(&mut self) -> String {
        let Some(view) = &mut self.tabs[self.now].view else {
            return String::new();
        };
        match view.typing() {
            Some(typed) if !typed.marked().is_empty() => typed.chosen(),
            _ => view.marked_text(),
        }
    }

    /// Lets other windows have what is marked. If the desktop is gone, the next event
    /// says so.
    pub fn copy_marked(&mut self) {
        let text = self.marked_text();
        let _ = self.window.copy(&text);
    }

    /// Copies what is marked in a field, and takes it out.
    pub fn cut_marked(&mut self) {
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        let focus = view.focus;
        let text = view.typing().map_or(String::new(), |typed| {
            let text = typed.chosen();
            if !text.is_empty() {
                typed.remove_marked();
            }
            text
        });
        if let Some(node) = focus.filter(|_| !text.is_empty()) {
            let _ = self.window.copy(&text);
            self.tell_typed(node, "");
            self.is_dirty = true;
        }
    }

    pub fn mark_all(&mut self) {
        let Some(view) = &mut self.tabs[self.now].view else {
            return;
        };
        match view.typing() {
            Some(typed) => typed.mark_all(),
            None => {
                view.mark_all();
                view.tell_marked();
            }
        }
        self.is_dirty = true;
    }

    /// Keys together with control that are about marks. Returns whether it was one.
    pub fn press_for_marks(&mut self, key: KeyEvent) -> bool {
        match key.letter() {
            'a' => self.mark_all(),
            'c' => self.copy_marked(),
            'x' => self.cut_marked(),
            _ => return false,
        }
        true
    }

    /// Does this do something in a text field, or on the page, together with control?
    pub fn is_for_text(&mut self, key: KeyEvent) -> bool {
        let is_far = matches!(key.code, keys::HOME | keys::END);
        let moves = matches!(
            key.code,
            keys::LEFT | keys::RIGHT | keys::BACKSPACE | keys::DELETE
        );
        let view = self.tabs[self.now].view.as_mut();
        is_far || moves && view.is_some_and(|view| view.typing().is_some())
    }

    /// Gives the keys to a text field, without changing what is marked there. Returns
    /// whether it is one.
    pub fn focus_text(&mut self, node: Id) -> bool {
        let Some(view) = &mut self.tabs[self.now].view else {
            return false;
        };
        let is_text = view.field(node).is_some_and(|field| {
            !field.is_off && matches!(field.kind, Kind::Text | Kind::Secret | Kind::Area)
        });
        if is_text && view.focus != Some(node) {
            let old = view.focus;
            view.focus_node(Some(node));
            let given = Vec::from([Given::Node(old)]);
            view.tell(Task::Event("focus", Some(node), given));
        }
        is_text
    }

    /// Whether something in the field with the cursor can be copied.
    pub fn has_marks_in_field(&mut self) -> bool {
        let view = self.tabs[self.now].view.as_mut();
        let typed = view.and_then(|view| view.typing());
        typed.is_some_and(|typed| !typed.chosen().is_empty())
    }
}

impl super::view::View {
    /// Someone marked something else.
    pub fn tell_marked(&mut self) {
        self.mark_count += 1;
        self.tell(Task::event("marked", None));
    }
}
