//! Draws the things of a page into the memory of the window.

use super::marks::Line;
use super::{Clip, Item, List, Shape};
use crate::css::color::Color;
use crate::css::style::{Image, Style};
use crate::flow::boxes::TextItem;
use crate::pages::tree::Id;
use crate::pictures::Picture;
use crate::pictures::store::Store;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use uno::drawing::{Area, Canvas, Corners, coverage, mix};

/// Films do not get larger than this.
const LARGEST_FILM: (i32, i32) = (4096, 2304);

/// What someone else knows better: pictures and what is in fields.
pub trait Others {
    fn pictures(&mut self) -> &mut Store;
    /// The whole address of a picture in a style.
    fn address(&self, address: &Arc<str>) -> Arc<str>;
    /// A drawing of the page in some size.
    fn drawing(&mut self, id: Id, style: &Style, size: (i32, i32)) -> Option<Picture>;
    /// The part of a text that someone marked, and the color for it.
    fn marked(&self, text: &TextItem) -> Option<(Range<usize>, u32)>;
    fn field(&mut self, surface: &mut Surface, item: &Item, area: Area);
    /// The controls of something that plays.
    fn sound(&mut self, surface: &mut Surface, node: Id, style: &Style, area: Area);
    /// The address of the picture that an element shows while there is nothing else.
    fn poster(&self, node: Id) -> Option<Arc<str>>;
    /// The size of a film, once it has pictures.
    fn film_size(&self, node: Id) -> Option<(i32, i32)>;
    /// What a film shows now, in some size or almost.
    fn film(&mut self, node: Id, size: (i32, i32)) -> Option<Arc<Picture>>;
    fn film_controls(&mut self, surface: &mut Surface, node: Id, area: Area);
}

/// The part of the window with the page.
pub struct Surface<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
    /// Nothing outside of this changes.
    clip: Area,
    /// How far the page is moved.
    pub shift: i32,
}

impl<'a> Surface<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32, clip: Area) -> Self {
        Self {
            pixels,
            width,
            height,
            clip: clip.overlap(&Area::new(0, 0, width, height)),
            shift: 0,
        }
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        let mut canvas = Canvas::new(self.pixels, self.width as u32, self.height as u32);
        canvas.clip = self.clip;
        canvas
    }

    /// The part of an area that can be seen.
    pub fn visible(&self, area: Area) -> Area {
        area.overlap(&self.clip)
    }

    /// Does something that cannot draw outside of an area with round corners.
    pub fn within(&mut self, clip: Clip, action: impl FnOnce(&mut Self)) {
        let before = self.clip;
        self.clip = clip.area.overlap(&before);
        if self.clip.is_empty() {
            self.clip = before;
            return;
        }
        // The corners come back afterwards, as much as they are outside.
        let mut saved: Vec<(Area, Vec<u32>)> = Vec::new();
        let area = clip.area;
        let Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } = clip.corners;
        let most = area.width.min(area.height) / 2 + 1;
        let size = |radius: i32| radius.min(most);
        let (one, two, three, four) = (
            size(top_left),
            size(top_right),
            size(bottom_right),
            size(bottom_left),
        );
        for corner in [
            Area::new(area.x, area.y, one, one),
            Area::new(area.right() - two, area.y, two, two),
            Area::new(area.right() - three, area.bottom() - three, three, three),
            Area::new(area.x, area.bottom() - four, four, four),
        ] {
            let corner = corner.overlap(&self.clip);
            if corner.is_empty() {
                continue;
            }
            let mut pixels = Vec::with_capacity((corner.width * corner.height) as usize);
            for y in corner.y..corner.bottom() {
                pixels.extend_from_slice(self.row(corner.x, y, corner.width));
            }
            saved.push((corner, pixels));
        }
        action(self);
        for (corner, pixels) in saved {
            let mut old = pixels.into_iter();
            for y in corner.y..corner.bottom() {
                for (x, pixel) in (corner.x..).zip(self.row(corner.x, y, corner.width)) {
                    let inside = coverage(&area, &clip.corners, x, y);
                    *pixel = mix(old.next().unwrap_or(0), *pixel, inside);
                }
            }
        }
        self.clip = before;
    }

    fn row(&mut self, x: i32, y: i32, width: i32) -> &mut [u32] {
        let start = (y * self.width + x) as usize;
        &mut self.pixels[start..start + width as usize]
    }

    /// Gives each pixel of an area that can be seen a color, which goes over what is
    /// there. `row` fills one row, from a place in the area on.
    pub fn colors(&mut self, area: Area, alpha: u32, mut row: impl FnMut(i32, i32, &mut [u32])) {
        let visible = self.visible(area);
        if visible.is_empty() || alpha == 0 {
            return;
        }
        let mut line = alloc::vec![0; visible.width as usize];
        for y in visible.y..visible.bottom() {
            row(visible.x - area.x, y - area.y, &mut line);
            for (pixel, &color) in self.row(visible.x, y, visible.width).iter_mut().zip(&line) {
                let share = color >> 24;
                let share = ((share + (share >> 7)) * alpha) >> 8;
                if share >= 256 {
                    *pixel = color & 0x00FF_FFFF;
                } else if share > 0 {
                    *pixel = mix(*pixel, color, share);
                }
            }
        }
    }

    /// Puts a picture there, which already has the right size.
    pub fn picture(&mut self, area: Area, picture: &Picture, alpha: u32) {
        let stride = picture.width as usize;
        self.colors(area, alpha, |x, y, line| {
            let start = y as usize * stride + x as usize;
            if let Some(from) = picture.pixels.get(start..start + line.len()) {
                line.copy_from_slice(from);
            }
        });
    }

    /// Draws the part of a page that is in an area.
    pub fn page(&mut self, list: &List, others: &mut dyn Others, area: Area) {
        let window = self.clip;
        self.clip = window.overlap(&area);
        let (is_dark, page) = match &list.page {
            Some(page) => (page.text.is_dark, Some(page.clone())),
            None => (false, None),
        };
        let base = if is_dark { 0x001B_1B20 } else { 0x00FF_FFFF };
        self.canvas().fill(window, base);
        if let Some(page) = page {
            let color = page.back_color.color(page.text.color);
            self.color(window, color, 256);
            let height = list.height.max(window.height);
            let whole = Area::new(window.x, window.y + self.shift, list.width, height);
            self.back_pictures(whole, &page, 256, others);
        }
        let shift = self.shift;
        for item in &list.items {
            let down = window.y + shift + item.hold.shift(-shift);
            let area = item.area.moved(window.x, down);
            // Shadows and letters reach a bit out of their boxes.
            let more = match &item.shape {
                Shape::Box(..) => item
                    .style
                    .shadows
                    .iter()
                    .map(|shadow| {
                        shadow.blur + shadow.spread.max(0) + shadow.y.abs().max(shadow.x.abs())
                    })
                    .max()
                    .unwrap_or(0),
                _ => item.area.height / 2,
            };
            if item.alpha == 0 || area.inside(-more).overlap(&self.clip).is_empty() {
                continue;
            }
            match item.clip {
                Some(clip) => {
                    let clip = Clip {
                        area: clip.area.moved(window.x, down),
                        ..clip
                    };
                    self.within(clip, |surface| surface.item(item, area, others));
                }
                None => self.item(item, area, others),
            }
        }
    }

    /// Fills an area with a color that can be see-through.
    pub fn color(&mut self, area: Area, color: Color, alpha: u32) {
        let share = (color.alpha() * alpha) >> 8;
        if share >= 256 {
            self.canvas().fill(area, color.plain());
        } else if share > 0 {
            self.canvas().shade(area, color.plain(), share);
        }
    }

    fn item(&mut self, item: &Item, area: Area, others: &mut dyn Others) {
        match &item.shape {
            Shape::Box(border, ends) => self.back(item, area, *border, *ends, others),
            Shape::Text {
                item: text,
                range,
                is_right_to_left,
                has_dots,
            } => {
                if let Some((marked, color)) = others.marked(text) {
                    let line = Line {
                        item: text,
                        range,
                        is_right_to_left: *is_right_to_left,
                        has_dots: *has_dots,
                    };
                    self.mark(area, line, &marked, color);
                }
                let ways = (*is_right_to_left, *has_dots);
                self.text(area, text, range.clone(), ways, item.alpha);
            }
            Shape::Bullet(bullet) => self.bullet(area, &item.style, bullet, item.alpha),
            Shape::Picture(address) => self.shown_picture(area, item, address, others),
            Shape::Field(_) => others.field(self, item, area),
            Shape::Sound(node) => others.sound(self, *node, &item.style, area),
            Shape::Film(node) => self.film(area, item, *node, others),
            Shape::Drawing(node) => {
                if let Some(drawing) = others.drawing(*node, &item.style, (area.width, area.height))
                {
                    self.picture(area, &drawing, item.alpha);
                }
            }
        }
    }

    /// A film, with its controls on top.
    fn film(&mut self, area: Area, item: &Item, node: Id, others: &mut dyn Others) {
        if area.is_empty() || self.clip.overlap(&area).is_empty() {
            return;
        }
        let style = &item.style;
        let mut is_shown = false;
        if let Some(natural) = others.film_size(node) {
            let (width, height) = fit(style.fit, natural, (area.width, area.height));
            // A single line at the edge is only from rounding.
            let whole = |size: i32, room: i32| if (size - room).abs() == 1 { room } else { size };
            let (width, height) = (whole(width, area.width), whole(height, area.height));
            // What is cut off does not have to be larger than any screen.
            let size = (width.min(LARGEST_FILM.0), height.min(LARGEST_FILM.1));
            if let Some(picture) = others.film(node, size) {
                let place = &style.fit_place;
                let x = area.x + place.0.or_zero(area.width - width);
                let y = area.y + place.1.or_zero(area.height - height);
                let clip = Clip {
                    area,
                    corners: Corners::default(),
                };
                let whole = Area::new(x, y, picture.width, picture.height);
                self.within(clip, |surface| surface.picture(whole, &picture, item.alpha));
                is_shown = true;
            }
        }
        if !is_shown && let Some(address) = others.poster(node) {
            self.shown_picture(area, item, &address, others);
        }
        others.film_controls(self, node, area);
    }

    fn shown_picture(&mut self, area: Area, item: &Item, address: &str, others: &mut dyn Others) {
        use crate::css::style::Fit;
        if area.is_empty() {
            return;
        }
        let style = &item.style;
        let store = others.pictures();
        let Some(natural) = store.size(address) else {
            return;
        };
        let (width, height) = fit(style.fit, natural, (area.width, area.height));
        let place = &style.fit_place;
        let x = place.0.or_zero(area.width - width);
        let y = place.1.or_zero(area.height - height);
        let Some(picture) = store.fitted(address, width, height) else {
            return;
        };
        let whole = Area::new(area.x + x, area.y + y, width, height);
        if matches!(style.fit, Fit::Cover | Fit::None) {
            let clip = Clip {
                area,
                corners: Corners::default(),
            };
            self.within(clip, |surface| surface.picture(whole, picture, item.alpha));
        } else {
            self.picture(whole, picture, item.alpha);
        }
    }

    /// A color that is only where a picture is.
    pub fn stencil(
        &mut self,
        area: Area,
        style: &Style,
        mask: &Image,
        alpha: u32,
        others: &mut dyn Others,
    ) {
        let Image::Address(address) = mask else {
            return;
        };
        let address = others.address(address);
        let store = others.pictures();
        let Some(natural) = store.size(&address) else {
            return;
        };
        let room = (area.width, area.height);
        let (width, height) = fit(crate::css::style::Fit::Contain, natural, room);
        let Some(picture) = store.fitted(&address, width, height) else {
            return;
        };
        let color = style.back_color.color(style.text.color);
        let share = (color.alpha() * alpha) >> 8;
        let place = Area::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let stride = width as usize;
        self.colors(place, share, |x, y, line| {
            let from = &picture.pixels[y as usize * stride + x as usize..];
            for (to, from) in line.iter_mut().zip(from) {
                *to = from & 0xFF00_0000 | color.plain();
            }
        });
    }
}

/// How large something gets in a room.
pub fn fit(how: crate::css::style::Fit, natural: (i32, i32), room: (i32, i32)) -> (i32, i32) {
    use crate::css::style::Fit;
    let by_width = |width: i32| {
        let height = i64::from(natural.1) * i64::from(width) / i64::from(natural.0.max(1));
        (width.max(1), (height as i32).max(1))
    };
    let by_height = |height: i32| {
        let width = i64::from(natural.0) * i64::from(height) / i64::from(natural.1.max(1));
        ((width as i32).max(1), height.max(1))
    };
    let is_wide =
        i64::from(natural.0) * i64::from(room.1) > i64::from(natural.1) * i64::from(room.0);
    match how {
        Fit::Fill => room,
        Fit::None => natural,
        Fit::Contain if is_wide => by_width(room.0),
        Fit::Contain => by_height(room.1),
        Fit::Cover if is_wide => by_height(room.1),
        Fit::Cover => by_width(room.0),
    }
}

/// Dots in the place of what is typed in secret.
pub fn dots(count: usize) -> String {
    core::iter::repeat_n('•', count).collect()
}
