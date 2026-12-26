//! Draws the parts of the screen that changed, from the back to the front, and
//! hands them to the kernel.

use super::blit::Target;
use super::layer;
use crate::bars::taskbar;
use crate::bars::topbar;
use crate::door::{self, Door};
use crate::frames::window::{self, Chrome, Window};
use crate::look::glass::GlassStyle;
use crate::panels::panel::PANEL_RADIUS;
use crate::state::Desktop;
use uno::drawing::{Area, Canvas};
use uno::screen;
use uno::text::Style;

/// The radius of the corners of the preview while dragging.
const PREVIEW_RADIUS: i32 = 18;

impl Desktop {
    fn preview_style(&self) -> GlassStyle {
        GlassStyle {
            tint: self.scheme.primary,
            tint_alpha: 64,
            ..GlassStyle::panel(&self.scheme)
        }
    }

    /// The panes of glass that are there now, from the back.
    fn panes(&self) -> alloc::vec::Vec<(u8, Area, GlassStyle)> {
        if self.guard.door.is_some() {
            let style = GlassStyle::panel(&self.scheme);
            return alloc::vec![(layer::PANEL, Door::card(self.size), style)];
        }
        let mut panes = alloc::vec::Vec::new();
        if !self.was_bare {
            panes.push((
                layer::TOPBAR,
                self.topbar_area(),
                GlassStyle::taskbar(&self.scheme),
            ));
            panes.push((
                layer::TASKBAR,
                self.layout.bar,
                GlassStyle::taskbar(&self.scheme),
            ));
        }
        if let Some(open) = &self.panel {
            panes.push((layer::PANEL, open.area, GlassStyle::panel(&self.scheme)));
        }
        if let Some(switcher) = &self.switcher {
            panes.push((
                layer::SWITCHER,
                switcher.area(self.size),
                GlassStyle::panel(&self.scheme),
            ));
        }
        panes
    }

    pub fn draw(&mut self) {
        let panes = self.panes();
        let parts = self.scene.parts(&panes);
        if parts.is_empty() {
            return;
        }
        let mut pixels = core::mem::take(&mut self.scene.pixels);
        for part in parts {
            self.compose(&mut pixels, part);
            let start = part.y as usize * self.size.0 as usize + part.x as usize;
            let place = (part.x as u32, part.y as u32);
            let size = (part.width as u32, part.height as u32);
            let result = screen::draw(&pixels[start..], self.size.0 as usize, place, size);
            if result.is_err() {
                self.is_done = true;
            }
        }
        self.scene.pixels = pixels;
    }

    fn canvas<'a>(&self, pixels: &'a mut [u32], clip: Area) -> Canvas<'a> {
        let mut canvas = Canvas::new(pixels, self.size.0 as u32, self.size.1 as u32);
        canvas.clip = clip;
        canvas
    }

    /// The door hides everything but the wallpaper.
    fn compose_door(&mut self, pixels: &mut [u32], part: Area) {
        let mut canvas = self.canvas(pixels, part);
        self.backdrop.draw(&mut canvas, &self.scheme);
        let Some(door) = &self.guard.door else {
            return;
        };
        let screen = self.size;
        let view = door::View {
            screen,
            scheme: &self.scheme,
            status: &self.status,
            number: self.choices.battery_number,
        };
        door.draw_behind(&mut canvas, &view);
        let card = Door::card(screen);
        if card.overlap(&part).is_empty() {
            return;
        }
        let style = GlassStyle::panel(&self.scheme);
        let pane = &mut self.scene.panel;
        if pane.is_stale {
            pane.glass
                .prepare(pixels, screen.0 as usize, screen, card, &style);
            pane.is_stale = false;
        }
        pane.glass
            .paint(pixels, screen.0 as usize, PANEL_RADIUS, &style, part);
        let mut canvas = Canvas::new(pixels, screen.0 as u32, screen.1 as u32);
        canvas.clip = part.overlap(&card);
        door.draw_card(&mut canvas, &view);
    }

    fn compose_pointer(&mut self, pixels: &mut [u32], part: Area) {
        let at = (i32::from(self.mouse.x), i32::from(self.mouse.y));
        self.pointer
            .draw(pixels, self.size, part, self.pointer_shape, at);
    }

    fn compose(&mut self, pixels: &mut [u32], part: Area) {
        if self.guard.door.is_some() {
            self.compose_door(pixels, part);
            self.compose_pointer(pixels, part);
            return;
        }
        // Behind the middle of the taskbar nothing shows, so there is no need to
        // draw it while the glass has what it needs. The round ends are not
        // part of that.
        let middle = self.layout.bar.inside(0);
        let middle = Area {
            x: middle.x + taskbar::RADIUS,
            width: middle.width - 2 * taskbar::RADIUS,
            ..middle
        };
        let top = self.topbar_area();
        let is_bare = self.was_bare;
        let is_bar_only = !is_bare
            && ((part.overlap(&middle) == part && !self.scene.taskbar.is_stale)
                || (part.overlap(&top) == part && !self.scene.topbar.is_stale));
        if !is_bar_only {
            self.compose_below(pixels, part);
            // The bar floats, with a soft shadow on what is below it.
            if !is_bare {
                self.canvas(pixels, part)
                    .shadow(self.layout.bar, taskbar::RADIUS, 16, 4, 0, 56);
            }
        }
        if !is_bare {
            self.compose_topbar(pixels, part);
            self.compose_taskbar(pixels, part);
        }
        self.compose_panel(pixels, part);
        self.compose_switcher(pixels, part);
        self.draw_question(&mut self.canvas(pixels, part));
        self.compose_pointer(pixels, part);
    }

    /// The wallpaper, the cards and the windows.
    fn compose_below(&mut self, pixels: &mut [u32], part: Area) {
        // Nothing below a window that covers all of the part can be seen.
        let covers = |window: &Window| {
            if !window.is_visible() || window.flight.is_some() {
                return false;
            }
            let radius = window.radius();
            let frame = window.frame();
            let tall = Area::new(
                frame.x + radius,
                frame.y,
                frame.width - 2 * radius,
                frame.height,
            );
            let wide = Area::new(
                frame.x,
                frame.y + radius,
                frame.width,
                frame.height - 2 * radius,
            );
            tall.overlap(&part) == part || wide.overlap(&part) == part
        };
        let lowest = self.windows.iter().rposition(covers);
        if lowest.is_none() {
            let mut canvas = self.canvas(pixels, part);
            self.backdrop.draw(&mut canvas, &self.scheme);
            self.draw_cards(&mut canvas);
        }
        let top = self.windows.iter().rposition(Window::is_visible);
        for i in lowest.unwrap_or(0)..self.windows.len() {
            if top == Some(i) {
                self.compose_preview(pixels, part);
            }
            self.compose_window(pixels, part, i);
        }
        if let Some(outline) = self.outline() {
            let color = self.scheme.primary;
            self.canvas(pixels, part)
                .round_line(outline, window::RADIUS, 2, color, 256);
        }
        for ghost in &self.ghosts {
            if ghost.reach().overlap(&part).is_empty() {
                continue;
            }
            let area = ghost.area();
            let alpha = ghost.alpha();
            self.canvas(pixels, part)
                .shadow(area, ghost.radius, 24, 8, 0, alpha * 90 / 256);
            Target {
                pixels,
                width: self.size.0,
                height: self.size.1,
                clip: part,
            }
            .scaled(area, &ghost.picture, ghost.size, ghost.radius, alpha);
        }
    }

    fn compose_window(&mut self, pixels: &mut [u32], part: Area, place: usize) {
        let window = &self.windows[place];
        if !window.is_visible() || window.reach().overlap(&part).is_empty() {
            return;
        }
        let is_active = self.active_id() == window.id;
        let frame = window.frame();
        if let Some(flight) = &window.flight {
            let Some(picture) = window::snapshot(window, &self.scheme, is_active) else {
                return;
            };
            let area = flight.area(frame);
            let alpha = flight.alpha();
            let radius = window.radius();
            self.canvas(pixels, part)
                .shadow(area, radius, 24, 8, 0, alpha * 90 / 256);
            Target {
                pixels,
                width: self.size.0,
                height: self.size.1,
                clip: part,
            }
            .scaled(area, &picture, (frame.width, frame.height), radius, alpha);
            return;
        }
        let chrome = Chrome {
            is_active,
            hover: self
                .hover_sign
                .filter(|(id, _)| *id == window.id)
                .map(|(_, sign)| sign),
        };
        window::draw(
            &mut self.canvas(pixels, part),
            window,
            &self.scheme,
            &chrome,
        );
    }

    /// The glass that shows where a dragged window would go.
    fn compose_preview(&mut self, pixels: &mut [u32], part: Area) {
        let area = self.preview.area;
        let alpha = self.preview.alpha();
        if alpha == 0 || area.is_empty() {
            return;
        }
        let style = self.preview_style();
        let read = crate::look::glass::needed(area, &style).overlap(&self.scene.screen());
        let screen = self.size;
        let pane = &mut self.scene.preview;
        if pane.is_stale && read.overlap(&part) == read {
            pane.glass
                .prepare(pixels, screen.0 as usize, screen, area, &style);
            pane.is_stale = false;
        }
        pane.glass.alpha = alpha;
        pane.glass
            .paint(pixels, screen.0 as usize, PREVIEW_RADIUS, &style, part);
    }

    pub fn topbar_area(&self) -> Area {
        Area::new(0, 0, self.size.0, topbar::HEIGHT)
    }

    fn compose_topbar(&mut self, pixels: &mut [u32], part: Area) {
        let bar = self.topbar_area();
        if bar.overlap(&part).is_empty() {
            return;
        }
        let style = GlassStyle::taskbar(&self.scheme);
        let screen = self.size;
        let layout = self.top_layout();
        let pane = &mut self.scene.topbar;
        if pane.is_stale {
            pane.glass
                .prepare(pixels, screen.0 as usize, screen, bar, &style);
            pane.is_stale = false;
        }
        pane.glass.paint(pixels, screen.0 as usize, 0, &style, part);
        let view = topbar::View {
            layout: &layout,
            scheme: &self.scheme,
            status: &self.status,
            island: &self.island,
            new_messages: self.messages.new_count(),
            hover: self.hover_top,
            number: self.choices.battery_number,
        };
        let mut canvas = Canvas::new(pixels, screen.0 as u32, screen.1 as u32);
        canvas.clip = part.overlap(&bar);
        topbar::draw(&mut canvas, &view);
    }

    fn compose_taskbar(&mut self, pixels: &mut [u32], part: Area) {
        let label = taskbar::label(&self.layout, &self.taskbar);
        let bar = self.layout.bar;
        let style = GlassStyle::taskbar(&self.scheme);
        let screen = self.size;
        if !bar.overlap(&part).is_empty() {
            let pane = &mut self.scene.taskbar;
            if pane.is_stale {
                pane.glass
                    .prepare(pixels, screen.0 as usize, screen, bar, &style);
                pane.is_stale = false;
            }
            pane.glass
                .paint(pixels, screen.0 as usize, taskbar::RADIUS, &style, part);
            let view = taskbar::View {
                layout: &self.layout,
                taskbar: &self.taskbar,
                scheme: &self.scheme,
                active: self.active().map(|window| window.app),
                is_launcher_open: self.is_launcher_open(),
                date: self.status.date,
            };
            let mut canvas = Canvas::new(pixels, screen.0 as u32, screen.1 as u32);
            canvas.clip = part.overlap(&bar);
            taskbar::draw(&mut canvas, &view);
        }
        if let Some((area, name)) = label {
            let mut canvas = self.canvas(pixels, part);
            canvas.shadow(area, 15, 12, 3, 0, 80);
            canvas.round(area, 15, self.scheme.container_highest, 256);
            canvas.write_in(area, Style::LABEL, name, self.scheme.on_surface);
        }
    }

    /// Draws a pane with what is on it at its place, and then shows it at
    /// `shown`, which can have another size, and as see-through as `alpha`
    /// says. `draw` gets the pixels and the area to keep to.
    fn lifted(
        &mut self,
        pixels: &mut [u32],
        part: Area,
        area: Area,
        (shown, alpha, radius): (Area, u32, i32),
        draw: impl FnOnce(&mut Self, &mut [u32], Area),
    ) {
        let area = area.overlap(&self.scene.screen());
        if area.is_empty() {
            return;
        }
        if shown == area && alpha >= 256 {
            if !area.overlap(&part).is_empty() {
                draw(self, pixels, part);
            }
            return;
        }
        if area.overlap(&part) != area {
            return;
        }
        let (mut below, mut above) = core::mem::take(&mut self.scene.spare);
        let width = self.size.0 as usize;
        let copy_out = |pixels: &[u32], to: &mut alloc::vec::Vec<u32>| {
            to.clear();
            for y in area.y..area.bottom() {
                let start = y as usize * width + area.x as usize;
                to.extend_from_slice(&pixels[start..start + area.width as usize]);
            }
        };
        copy_out(pixels, &mut below);
        draw(self, pixels, area);
        copy_out(pixels, &mut above);
        for (row, from) in (area.y..).zip(below.chunks_exact(area.width as usize)) {
            let start = row as usize * width + area.x as usize;
            pixels[start..start + from.len()].copy_from_slice(from);
        }
        Target {
            pixels,
            width: self.size.0,
            height: self.size.1,
            clip: part,
        }
        .scaled(shown, &above, (area.width, area.height), radius, alpha);
        self.scene.spare = (below, above);
    }

    fn compose_panel(&mut self, pixels: &mut [u32], part: Area) {
        let Some(open) = &self.panel else {
            return;
        };
        let area = open.area;
        let lift = if open.is_at_rest() {
            (area, 256, PANEL_RADIUS)
        } else {
            let (shown, alpha) = open.lift();
            let radius = PANEL_RADIUS * shown.width / area.width.max(1);
            (shown, alpha, radius)
        };
        let style = GlassStyle::panel(&self.scheme);
        self.lifted(pixels, part, area, lift, |desktop, pixels, clip| {
            let screen = desktop.size;
            let pane = &mut desktop.scene.panel;
            if pane.is_stale {
                pane.glass
                    .prepare(pixels, screen.0 as usize, screen, area, &style);
                pane.is_stale = false;
            }
            pane.glass
                .paint(pixels, screen.0 as usize, PANEL_RADIUS, &style, clip);
            desktop.draw_panel(pixels, clip.overlap(&area));
        });
    }

    fn compose_switcher(&mut self, pixels: &mut [u32], part: Area) {
        let Some(switcher) = &self.switcher else {
            return;
        };
        let area = switcher.area(self.size);
        if area.overlap(&part).is_empty() {
            return;
        }
        let style = GlassStyle::panel(&self.scheme);
        let screen = self.size;
        let pane = &mut self.scene.switcher;
        if pane.is_stale {
            pane.glass
                .prepare(pixels, screen.0 as usize, screen, area, &style);
            pane.is_stale = false;
        }
        pane.glass
            .paint(pixels, screen.0 as usize, PANEL_RADIUS, &style, part);
        switcher.draw(
            pixels,
            screen,
            part.overlap(&area),
            &self.scheme,
            &self.windows,
        );
    }
}
