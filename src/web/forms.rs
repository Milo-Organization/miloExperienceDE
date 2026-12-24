//! What someone does with the forms on a page that is open, and how they look.

use super::draw::{self, BAR};
use super::form::{self, Input, Kind};
use super::layout::Content;
use super::load::Loaded;
use super::view::View;
use super::{Browser, Target};
use alloc::string::ToString;
use uno::drawing::{Area, Canvas};
use uno::icons::Icon;
use uno::keys;
use uno::screen::KeyEvent;
use uno::text::Style;
use uno::widgets::{Button, Hover, Kind as ButtonKind, TextField, Touch, Ui};

/// The height of an entry in a list of choices.
const ROW: i32 = 34;
const EDGE: i32 = 8;

/// A list that is open.
#[derive(Clone, Copy)]
pub struct Open {
    /// A place in `Page::fields`.
    pub field: usize,
    /// The first option that is seen.
    pub first: usize,
}

impl View {
    /// Where a field is on the page.
    pub fn field_area(&self, place: usize) -> Option<Area> {
        let mut pieces = self.layout.pieces.iter();
        let piece = pieces.find(|piece| matches!(piece.content, Content::Field(p) if p == place));
        piece.map(|piece| piece.area)
    }

    pub fn field_at(&self, x: i32, y: i32) -> Option<usize> {
        self.layout
            .pieces
            .iter()
            .find_map(|piece| match piece.content {
                Content::Field(place) if piece.area.contains(x, y) => Some(place),
                _ => None,
            })
    }

    fn option_count(&self, field: usize) -> usize {
        match &self.page.fields[field].kind {
            Kind::Choice(options) => options.len(),
            _ => 0,
        }
    }

    /// The open list in the window, and how many options fit into it.
    pub fn list_area(&self, window: Area) -> Option<(Area, usize)> {
        let open = self.open?;
        let field = self.field_area(open.field)?.moved(0, BAR - self.scroll);
        let page = draw::page_area(window);
        let most = ((page.height - 4 * EDGE) / ROW).clamp(1, 12) as usize;
        let count = self.option_count(open.field).min(most);
        let height = count as i32 * ROW + 2 * EDGE;
        let y = (field.bottom() + 4).min(page.bottom() - height - EDGE);
        Some((
            Area::new(field.x, y.max(page.y), field.width.max(120), height),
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

    fn choose(&mut self, option: usize) {
        if let Some(open) = self.open.take() {
            self.inputs[open.field] = Input::Chosen(option);
        }
    }

    /// The text field that gets what is typed.
    pub fn typing(&mut self) -> Option<&mut TextField> {
        match &mut self.inputs[self.focus?] {
            Input::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Goes to the next text field, or the one before.
    fn focus_next(&mut self, is_back: bool, height: i32) {
        let places = self
            .layout
            .pieces
            .iter()
            .filter_map(|piece| match piece.content {
                Content::Field(place) if matches!(self.inputs[place], Input::Text(_)) => {
                    Some(place)
                }
                _ => None,
            });
        let next = match (self.focus, is_back) {
            (None, false) => places.clone().next(),
            (None, true) => places.clone().next_back(),
            (Some(now), false) => places.clone().skip_while(|&p| p != now).nth(1),
            (Some(now), true) => places.clone().take_while(|&p| p != now).last(),
        };
        self.focus = next;
        if let Some(area) = next.and_then(|next| self.field_area(next)) {
            let is_seen = area.y >= self.scroll && area.bottom() <= self.scroll + height;
            if !is_seen {
                self.goal = (area.y - height / 3).clamp(0, self.last(height));
            }
        }
    }

    pub fn draw_field(
        &self,
        canvas: &mut Canvas,
        ui: &Ui,
        place: usize,
        area: Area,
        hover: &Hover<Target>,
    ) {
        let scheme = &ui.scheme;
        let field = &self.page.fields[place];
        let touch = hover.touch(Target::Input(place));
        let middle = area.y + area.height / 2;
        match (&field.kind, &self.inputs[place]) {
            (_, Input::Text(text)) => {
                let has_focus = self.focus == Some(place);
                text.draw_in(canvas, ui, area, has_focus);
                if !has_focus && text.text().next().is_none() {
                    let room = Area::new(area.x + 15, area.y, area.width - 30, area.height);
                    let color = scheme.on_surface_quiet;
                    canvas.write_left(room, Style::BODY, &field.hint, color);
                }
            }
            (Kind::Button, _) => {
                let mut button = Button::new(&field.value, ButtonKind::Tonal);
                button.touch = touch;
                button.draw(canvas, ui, area);
            }
            (Kind::Choice(options), &Input::Chosen(chosen)) => {
                let fill = ui.touched(scheme.container_highest, scheme.on_surface, touch);
                canvas.round(area, 12, fill, 256);
                let text = options.get(chosen).map_or("", |(text, _)| text);
                let room = Area::new(area.x + 14, area.y, area.width - 48, area.height);
                canvas.write_left(room, Style::BODY, text, scheme.on_surface);
                let arrow = Area::new(area.right() - 30, area.y, 20, area.height);
                canvas.icon(arrow, 16, Icon::ARROW_DOWN, scheme.on_surface_quiet);
            }
            (kind, &Input::On(is_on)) => {
                let size = 20;
                let mark = Area::new(area.x + 2, middle - size / 2, size, size);
                let radius = if *kind == Kind::Radio { size / 2 } else { 6 };
                if touch != Touch::None {
                    canvas.round(mark.inside(-5), radius + 5, scheme.on_surface, 24);
                }
                if is_on {
                    canvas.round(mark, radius, scheme.primary, 256);
                    if *kind == Kind::Radio {
                        canvas.circle(mark.x + size / 2, middle, 4, scheme.on_primary, 256);
                    } else {
                        canvas.icon(mark, 16, Icon::CHECK, scheme.on_primary);
                    }
                } else {
                    canvas.round_line(mark, radius, 2, scheme.outline, 256);
                }
            }
            _ => {}
        }
    }

    /// The open list, above everything else on the page.
    pub fn draw_list(&self, canvas: &mut Canvas, ui: &Ui, hover: &Hover<Target>) {
        let (Some((area, count)), Some(open)) = (self.list_area(canvas.area()), self.open) else {
            return;
        };
        let Kind::Choice(options) = &self.page.fields[open.field].kind else {
            return;
        };
        let scheme = &ui.scheme;
        canvas.round(area, 14, scheme.container_high, 256);
        canvas.round_line(area, 14, 1, scheme.outline, 120);
        let shown = options.iter().enumerate().skip(open.first).take(count);
        for (row, (place, (text, _))) in shown.enumerate() {
            let y = area.y + EDGE + row as i32 * ROW;
            let line = Area::new(area.x + 6, y, area.width - 12, ROW);
            let is_chosen = matches!(self.inputs[open.field], Input::Chosen(c) if c == place);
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
    pub fn click_field(&mut self, place: usize) {
        let window = self.room();
        let Some(view) = &mut self.view else {
            return;
        };
        self.is_dirty = true;
        match (&view.page.fields[place].kind, &view.inputs[place]) {
            (Kind::Button, _) => self.send(Some(place), place),
            (_, Input::On(_)) => form::turn(&view.page.fields, &mut view.inputs, place),
            (_, &Input::Chosen(chosen)) => {
                view.open = Some(Open {
                    field: place,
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
        if let Some(view) = &mut self.view {
            view.choose(option);
            self.hover.clear();
            self.is_dirty = true;
        }
    }

    /// Keys while a text field of the page has the focus, or a list is open.
    /// Returns whether the key was for that.
    pub fn press_in_form(&mut self, key: KeyEvent) -> bool {
        let height = draw::page_area(self.room()).height;
        let Some(view) = &mut self.view else {
            return false;
        };
        if key.code == keys::TAB {
            view.open = None;
            view.focus_next(key.held & KeyEvent::SHIFT != 0, height);
            return true;
        }
        if view.open.is_some() && key.code == keys::ESCAPE {
            view.open = None;
            return true;
        }
        let focus = view.focus;
        let Some(text) = view.typing() else {
            return false;
        };
        match key.code {
            keys::ESCAPE => view.focus = None,
            keys::ENTER => {
                if let Some(place) = focus {
                    self.send(None, place);
                }
            }
            keys::PAGE_UP | keys::PAGE_DOWN | keys::UP | keys::DOWN => return false,
            _ => text.press(key),
        }
        true
    }

    /// Sends the form that a field is in.
    fn send(&mut self, button: Option<usize>, place: usize) {
        let Some(view) = &mut self.view else {
            return;
        };
        view.focus = None;
        let fields = &view.page.fields;
        let number = fields[place].form;
        // Enter does what the first button of the form is for.
        let mut buttons = (0..fields.len())
            .filter(|&place| fields[place].form == number && fields[place].kind == Kind::Button);
        let button = button.or_else(|| buttons.next());
        let answer = form::answer(fields, &view.inputs, number, button);
        let form = &view.page.forms[number];
        if view.address.is_secure && !form.address.is_secure {
            let problem = "this form would send what you typed without a secure connection, \
                           so it was stopped";
            let address = form.address.clone();
            self.show(View::new(Loaded {
                address,
                content: Err(problem.to_string()),
            }));
        } else if form.is_post {
            let address = form.address.clone();
            self.load(address, Some(answer), false);
        } else {
            let address = form::with_question(&form.address, &answer);
            self.load(address, None, false);
        }
    }
}
